FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS base

FROM base AS probe
RUN apt-get update && apt-get install -y --no-install-recommends rustc gcc libc6-dev
WORKDIR /src
COPY enterprise.rs preflight.rs host_based.rs ./
RUN rustc --edition 2021 host_based.rs -o /host-based

FROM base
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        git openssh-server python3 sudo procps socat \
    && rm -f /etc/ssh/ssh_host_* && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /run/sshd /usr/libexec \
    && ln -s /usr/lib/openssh/ssh-keysign /usr/libexec/ssh-keysign \
    && useradd -m -s /bin/bash lab && useradd -m -s /bin/bash alternate \
    && useradd -m -s /usr/sbin/nologin deployer
COPY --from=probe /host-based /usr/local/bin/host-based
COPY provision.py /usr/local/bin/provision.py
CMD ["sleep", "infinity"]
