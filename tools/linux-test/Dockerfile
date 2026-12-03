FROM rust:1-bookworm

RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      dbus-daemon dbus-bin dbus-user-session gnome-keyring \
      gcc-x86-64-linux-gnu libc6-dev-amd64-cross \
 && rm -rf /var/lib/apt/lists/* \
 && rustup component add clippy rustfmt \
 && rustup target add x86_64-unknown-linux-gnu

COPY entrypoint.sh /usr/local/bin/linux-test
RUN chmod +x /usr/local/bin/linux-test

ENV CARGO_TARGET_DIR=/target \
    CC_x86_64_unknown_linux_gnu=x86_64-linux-gnu-gcc \
    CARGO_TERM_COLOR=never
WORKDIR /work
ENTRYPOINT ["/usr/local/bin/linux-test"]
