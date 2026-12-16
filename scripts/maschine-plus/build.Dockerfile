# The Maschine+ build environment: Ubuntu 22.04 (glibc 2.35, NativeOS's) and the tools
# to build DECKARD and its stick image. Rust comes later, from the mounted cache (the version mise pins).
FROM ubuntu:22.04
ENV DEBIAN_FRONTEND=noninteractive
# The main archive is sometimes mid-sync: fall back to a mirror.
RUN set -e; \
    for mirror in "" http://mirrors.edge.kernel.org/ubuntu http://mirror.math.princeton.edu/pub/ubuntu; do \
        if [ -n "$mirror" ]; then sed -i "s|http://[a-z.]*ubuntu.com/ubuntu|$mirror|; s|http://mirrors.edge.kernel.org/ubuntu|$mirror|" /etc/apt/sources.list; fi; \
        rm -rf /var/lib/apt/lists/*; \
        if apt-get update -qq 2>&1 | tee /tmp/apt.log && ! grep -qE '^(E|W):' /tmp/apt.log \
            && apt-get install -y -qq build-essential pkg-config libasound2-dev curl ca-certificates fdisk e2fsprogs bzip2 bmap-tools lbzip2 systemd passwd; then \
            exit 0; \
        fi; \
    done; exit 1
