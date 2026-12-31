use crate::{
    profiles::{Authentication, Server},
    storage::Result,
};
use security_framework::passwords::{
    delete_generic_password, generic_password, set_generic_password, PasswordOptions,
};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

const SERVICE: &str = "com.hgmlabs.deploy-tower.ssh";
const NOT_FOUND: i32 = -25300;

pub type Secret = Zeroizing<Vec<u8>>;

#[derive(PartialEq, Eq)]
pub struct Credential(String);

impl Credential {
    pub fn for_server(server: &Server) -> Option<Self> {
        if !matches!(
            server.profile.authentication,
            Authentication::Password | Authentication::PrivateKey | Authentication::Certificate
        ) || server.profile.certificate_agent
        {
            return None;
        }
        // Never reuse a credential for a different endpoint, account or identity.
        let mut binding = server.profile.clone();
        binding.name.clear();
        binding.timeout = 0;
        let digest = Sha256::digest(serde_json::to_vec(&binding).ok()?);
        Some(Self(format!("{}:{:x}", server.id, digest)))
    }

    pub fn read(&self) -> Result<Option<Secret>> {
        let options = PasswordOptions::new_generic_password(SERVICE, &self.0);
        match generic_password(options) {
            Ok(bytes) => Ok(Some(Secret::new(bytes))),
            Err(error) if error.code() == NOT_FOUND => Ok(None),
            Err(_) => Err("Keychain access denied. Enter the credential manually.".into()),
        }
    }

    pub fn save(&self, secret: &[u8]) -> Result<()> {
        set_generic_password(SERVICE, &self.0, secret).map_err(|_| {
            "Keychain could not save the credential. Sign in with Remember off.".into()
        })
    }

    pub fn remove(&self) -> Result<()> {
        match delete_generic_password(SERVICE, &self.0) {
            Ok(()) => Ok(()),
            Err(error) if error.code() == NOT_FOUND => Ok(()),
            Err(_) => Err(
                "Keychain could not remove the saved credential. Unlock Keychain and retry.".into(),
            ),
        }
    }
}

pub fn forget(server: &Server) -> Result<()> {
    if let Some(credential) = Credential::for_server(server) {
        credential.remove()?;
    }
    Ok(())
}
