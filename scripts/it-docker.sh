#!/usr/bin/env bash
# Runs the live SSH tests' server in Docker on a Mac (or any machine with
# Docker): Ubuntu 24.04 with systemd, sshd on 127.0.0.1:2222, Fail2ban, ufw,
# nginx, Docker and cron, set up like scripts/it-sshd.sh does on Linux.
#   bash scripts/it-docker.sh        # start; prints the variables to export
#   bash scripts/it-docker.sh rocky  # Rocky Linux 9 with firewalld, on port 2223
#   bash scripts/it-docker.sh mosh   # Ubuntu with Mosh, on port 2224
#   bash scripts/it-docker.sh podman # Rocky Linux 9 with Podman and no Docker, on port 2225
#   bash scripts/it-docker.sh stop   # remove them all
# The last three are for the tests that need them; start the first one too.
set -euo pipefail
NAME=orbital-it
if [ "${1:-}" = stop ]; then docker rm -fv "$NAME" "$NAME-rocky" "$NAME-mosh" "$NAME-podman" >/dev/null 2>&1 || true; exit 0; fi
DIR=$(cd "$(dirname "$0")" && pwd)
KEYDIR="${KEYDIR:-${TMPDIR:-/tmp}/orbital-it-keys}"
PASS="${ORBITAL_IT_PASS:-s3cret-Pass}"
# The user the tests sign in as, with a password and sudo.
ACCOUNT="id orbital >/dev/null 2>&1 || useradd -m -s /bin/bash orbital
echo 'orbital:$PASS' | chpasswd
echo 'orbital ALL=(ALL) ALL' > /etc/sudoers.d/orbital && chmod 440 /etc/sudoers.d/orbital"
if [ "${1:-}" = rocky ]; then
  docker rm -f "$NAME-rocky" >/dev/null 2>&1 || true
  docker run -d --name "$NAME-rocky" --privileged --cgroupns=host -v /sys/fs/cgroup:/sys/fs/cgroup:rw --tmpfs /run \
    -p 127.0.0.1:2223:22 rockylinux/rockylinux:9-ubi-init /sbin/init >/dev/null
  docker exec -i "$NAME-rocky" bash -s >&2 <<SETUP
set -e
dnf install -y -q openssh-server sudo firewalld iproute
$ACCOUNT
systemctl enable --now sshd firewalld
SETUP
  echo "export ORBITAL_IT_FIREWALLD_PORT=2223"
  exit 0
fi
if [ "${1:-}" = podman ]; then
  docker rm -fv "$NAME-podman" >/dev/null 2>&1 || true
  # Podman's storage must not sit on Docker's overlay: a volume of its own, for root and for the user.
  docker run -d --name "$NAME-podman" --privileged --cgroupns=host -v /sys/fs/cgroup:/sys/fs/cgroup:rw --tmpfs /run \
    -v /var/lib/containers -v /home -p 127.0.0.1:2225:22 rockylinux/rockylinux:9-ubi-init /sbin/init >/dev/null
  docker exec -i "$NAME-podman" bash -s >&2 <<SETUP
set -e
dnf install -y -q openssh-server sudo podman iproute
$ACCOUNT
systemctl enable --now sshd
# The image lost what lets a user have containers of their own.
chmod u+s /usr/bin/newuidmap /usr/bin/newgidmap
SETUP
  echo "export ORBITAL_IT_PODMAN_PORT=2225"
  exit 0
fi
if [ "${1:-}" = mosh ]; then
  docker rm -f "$NAME-mosh" >/dev/null 2>&1 || true
  # NET_ADMIN is for losing packets on purpose: tc qdisc add dev eth0 root netem loss 20% delay 60ms
  docker run -d --name "$NAME-mosh" --cap-add NET_ADMIN -p 127.0.0.1:2224:22 -p 127.0.0.1:60001-60006:60001-60006/udp \
    ubuntu:24.04 sleep infinity >/dev/null
  docker exec -i "$NAME-mosh" bash -s >&2 <<SETUP
set -e
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq && apt-get install -y -qq openssh-server sudo mosh less procps iproute2
$ACCOUNT
mkdir -p /run/sshd && /usr/sbin/sshd
SETUP
  echo "export ORBITAL_IT_MOSH_PORT=2224"
  exit 0
fi
docker build -q -t orbital-it:24.04 "$DIR/it-docker" >/dev/null
docker rm -f "$NAME" >/dev/null 2>&1 || true
docker run -d --name "$NAME" --privileged --cgroupns=host -v /sys/fs/cgroup:/sys/fs/cgroup:rw \
  --tmpfs /run --tmpfs /run/lock -v /var/lib/docker -v /var/lib/containerd \
  -p 127.0.0.1:2222:2222 orbital-it:24.04 >/dev/null
for _ in $(seq 1 40); do docker exec "$NAME" systemctl is-system-running 2>/dev/null | grep -qE 'running|degraded' && break; sleep 1; done
mkdir -p "$KEYDIR"
# Both halves: a temporary folder's cleaner may have taken one.
[ -f "$KEYDIR/id_ed25519" ] && [ -f "$KEYDIR/id_ed25519.pub" ] || { rm -f "$KEYDIR/id_ed25519" "$KEYDIR/id_ed25519.pub"; ssh-keygen -q -t ed25519 -N '' -f "$KEYDIR/id_ed25519"; }
[ -f "$KEYDIR/id_enc" ] && [ -f "$KEYDIR/id_enc.pub" ] || { rm -f "$KEYDIR/id_enc" "$KEYDIR/id_enc.pub"; ssh-keygen -q -t ed25519 -N 'keypass' -f "$KEYDIR/id_enc"; }
docker exec -i "$NAME" bash -s <<SETUP
set -e
id orbital >/dev/null 2>&1 || useradd -m -s /bin/bash orbital
echo 'orbital:$PASS' | chpasswd
echo 'orbital ALL=(ALL) ALL' > /etc/sudoers.d/orbital && chmod 440 /etc/sudoers.d/orbital
mkdir -p /home/orbital/.ssh
echo '$(cat "$KEYDIR/id_ed25519.pub")' > /home/orbital/.ssh/authorized_keys
echo '$(cat "$KEYDIR/id_enc.pub")' >> /home/orbital/.ssh/authorized_keys
chown -R orbital:orbital /home/orbital/.ssh && chmod 700 /home/orbital/.ssh && chmod 600 /home/orbital/.ssh/authorized_keys
mkdir -p /etc/orbital-it && echo 'mode=ok' > /etc/orbital-it/app.conf && chmod 644 /etc/orbital-it/app.conf
# Port 2222 as in CI (the tests check it from inside the server too); 22 as usual.
printf 'Port 22\nPort 2222\nPasswordAuthentication yes\nKbdInteractiveAuthentication no\n' > /etc/ssh/sshd_config.d/10-orbital-it.conf
# Ubuntu 24.04 starts sshd from ssh.socket, which listens on 22 only: use the service.
systemctl disable --now ssh.socket >/dev/null 2>&1 || true
systemctl enable ssh >/dev/null 2>&1 || true
usermod -aG docker orbital || true
# ufw on, with SSH allowed, as on a real server.
ufw allow 22/tcp >/dev/null && ufw allow 2222/tcp >/dev/null && ufw --force enable >/dev/null || true
systemctl restart ssh fail2ban
SETUP
sleep 2
cat <<ENV
export ORBITAL_IT_HOST=127.0.0.1 ORBITAL_IT_PORT=2222 ORBITAL_IT_USER=orbital ORBITAL_IT_PASS='$PASS'
export ORBITAL_IT_KEY=$KEYDIR/id_ed25519 ORBITAL_IT_ENC_KEY=$KEYDIR/id_enc
export ORBITAL_IT_UFW=1 ORBITAL_IT_FAIL2BAN=1 ORBITAL_IT_USERS=1 ORBITAL_IT_NGINX=1
ENV
