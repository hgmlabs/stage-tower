#!/bin/bash
# Sign and notarize the app before creating its distribution disk image.
set -euo pipefail

for name in APPLE_CERTIFICATE_BASE64 APPLE_CERTIFICATE_PASSWORD APPLE_API_KEY_ID APPLE_API_ISSUER_ID APPLE_API_PRIVATE_KEY; do
  if [[ -z "${!name:-}" ]]; then
    echo "Set the GitHub Actions secret $name." >&2
    exit 1
  fi
done

app=${1:?Pass the Stage Tower app bundle.}
output=${2:?Pass a new installer directory.}
[[ -d "$app" && ! -e "$output" ]]
version=$(/usr/bin/plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
name="Stage-Tower-$version-macos-arm64"
umask 077
work=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/stage-tower-sign.XXXXXXXX")
keychain="$work/signing.keychain-db"
search_list=(/usr/bin/security list-keychains -d user -s)
cleanup() {
  local status=$?
  if [[ -f "$keychain" ]]; then
    "${search_list[@]}" || status=1
    /usr/bin/security delete-keychain "$keychain" || status=1
  fi
  rm -rf -- "$work" || status=1
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'printf "Apple signing failed at sign-macos.sh line %s.\n" "$LINENO" >&2' ERR

printf '%s' "$APPLE_CERTIFICATE_BASE64" | /usr/bin/base64 -D > "$work/identity.p12"
printf '%s\n' "$APPLE_API_PRIVATE_KEY" > "$work/notary.p8"
password=$APPLE_CERTIFICATE_PASSWORD
key_id=$APPLE_API_KEY_ID
issuer=$APPLE_API_ISSUER_ID
unset APPLE_CERTIFICATE_BASE64 APPLE_CERTIFICATE_PASSWORD APPLE_API_KEY_ID APPLE_API_ISSUER_ID APPLE_API_PRIVATE_KEY

keychain_password=$(/usr/bin/openssl rand -hex 32)
/usr/bin/security list-keychains -d user > "$work/original-keychains"
while IFS='"' read -r _ path _; do
  if [[ -n "$path" ]]; then search_list+=("$path"); fi
done < "$work/original-keychains"
/usr/bin/security create-keychain -p "$keychain_password" "$keychain"
"${search_list[@]}" "$keychain"
/usr/bin/security set-keychain-settings -lut 7200 "$keychain"
/usr/bin/security unlock-keychain -p "$keychain_password" "$keychain"
if ! /usr/bin/security import "$work/identity.p12" -f pkcs12 -k "$keychain" -P "$password" -T /usr/bin/codesign; then
  echo 'Could not import the P12. Check the Base64 export and its export password.' >&2
  exit 1
fi
unset password
identity=$(/usr/bin/security find-identity -v -p codesigning "$keychain" | awk '/"Developer ID Application: / {print $2}')
if [[ ! "$identity" =~ ^[[:xdigit:]]{40}$ ]]; then
  echo 'Supply one valid Developer ID Application identity and its private key in the P12.' >&2
  exit 1
fi
/usr/bin/security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$keychain_password" "$keychain" >/dev/null
unset keychain_password
umask 022

notarize() {
  local submission=$1 target=$2 receipt="$work/receipt.json"
  xcrun notarytool submit "$submission" --key "$work/notary.p8" --key-id "$key_id" --issuer "$issuer" \
    --wait --timeout 45m --no-progress --output-format json > "$receipt"
  /usr/bin/jq -r '"Notary submission " + .id + " · " + .status' "$receipt"
  /usr/bin/jq -e '.status == "Accepted"' "$receipt" >/dev/null
  xcrun stapler staple "$target"
  xcrun stapler validate "$target"
}

/usr/bin/codesign --force --sign "$identity" --options runtime --timestamp "$app"
/usr/bin/codesign --verify --strict --deep "$app"
/usr/bin/ditto -c -k --keepParent "$app" "$work/notary.zip"
notarize "$work/notary.zip" "$app"
/usr/sbin/spctl --assess --type execute "$app"

node scripts/release.mjs --dmg "$app" "$output"
image="$output/$name.dmg"
/usr/bin/codesign --force --sign "$identity" --timestamp --identifier com.hgmlabs.stage-tower.dmg "$image"
notarize "$image" "$image"
/usr/bin/codesign --verify --strict "$image"
/usr/sbin/spctl --assess --type open --context context:primary-signature "$image"
