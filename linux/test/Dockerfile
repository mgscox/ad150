# A Debian desktop without the desktop: systemd, the three browsers and a user called "tester".
# test.sh in this folder builds and uses it.
FROM rust:1.100.0-bookworm
RUN rustup component add rustfmt clippy \
 && apt-get update && apt-get install -y --no-install-recommends cmake clang curl ca-certificates openssl gnupg procps psmisc shellcheck libgtk-4-dev libadwaita-1-dev \
      systemd systemd-sysv libpam-systemd dbus dbus-user-session libnss3-tools chromium \
      xvfb xauth xdotool x11-utils imagemagick openbox at-spi2-core fonts-dejavu-core \
 && curl -fsSL https://dl.google.com/linux/linux_signing_key.pub | gpg --dearmor > /usr/share/keyrings/google.gpg \
 && echo "deb [arch=amd64 signed-by=/usr/share/keyrings/google.gpg] https://dl.google.com/linux/chrome/deb/ stable main" > /etc/apt/sources.list.d/google-chrome.list \
 && curl -fsSL https://packages.microsoft.com/keys/microsoft.asc | gpg --dearmor > /usr/share/keyrings/microsoft.gpg \
 && echo "deb [arch=amd64 signed-by=/usr/share/keyrings/microsoft.gpg] https://packages.microsoft.com/repos/edge stable main" > /etc/apt/sources.list.d/microsoft-edge.list \
 && apt-get update && apt-get install -y --no-install-recommends google-chrome-stable microsoft-edge-stable \
 && useradd -m -s /bin/bash tester
# The tests need a newer Node than Debian's.
RUN cd /tmp && site=https://nodejs.org/dist/latest-v24.x && curl -fsSL $site/SHASUMS256.txt -o sums \
 && file=$(grep -o 'node-v24[^ ]*linux-x64.tar.gz' sums) && curl -fsSLO $site/$file && grep " $file\$" sums | sha256sum -c \
 && tar -xzf $file -C /usr/local --strip-components=1 --no-same-owner && rm $file sums
# Docker's own rules for system calls, plus the ones with which a browser shuts its parts in. Without
# them it would need --no-sandbox, and be another browser than the one people use.
RUN curl -fsSL https://raw.githubusercontent.com/moby/profiles/seccomp/v0.1.0/seccomp/default.json -o /tmp/default.json \
 && node -e 'const rules = JSON.parse(fs.readFileSync("/tmp/default.json")); \
      rules.syscalls.push({ names: ["clone", "clone3", "unshare"], action: "SCMP_ACT_ALLOW" }); \
      fs.writeFileSync("/seccomp.json", JSON.stringify(rules))'
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
