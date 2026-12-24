# Run as root on the test server by live_ssh.rs: a certificate for @NAME@ as certbot keeps it,
# an nginx site for it on port 80 only, and a stand-in for Let's Encrypt.
set -e
n=@NAME@; d=/etc/letsencrypt; t=$(mktemp -d)
mkdir -p $d/live/$n $d/archive/$n $d/renewal
openssl req -x509 -newkey rsa:2048 -nodes -days 900 -subj "/CN=Test CA" -keyout $t/ca.key -out $t/ca.pem 2>/dev/null
openssl req -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -subj /CN=$n -keyout $d/archive/$n/privkey1.pem -out $t/csr 2>/dev/null
echo "subjectAltName=DNS:$n" > $t/ext
openssl x509 -req -in $t/csr -CA $t/ca.pem -CAkey $t/ca.key -CAcreateserial -days 80 -extfile $t/ext -out $d/archive/$n/cert1.pem 2>/dev/null
cp $t/ca.pem $d/archive/$n/chain1.pem
cat $d/archive/$n/cert1.pem $t/ca.pem > $d/archive/$n/fullchain1.pem
for f in cert chain fullchain privkey; do ln -sf ../../archive/$n/${f}1.pem $d/live/$n/$f.pem; done
cat > $d/renewal/$n.conf <<X
version = 2.9.0
archive_dir = $d/archive/$n
cert = $d/live/$n/cert.pem
privkey = $d/live/$n/privkey.pem
chain = $d/live/$n/chain.pem
fullchain = $d/live/$n/fullchain.pem
[renewalparams]
account = 0123456789abcdef0123456789abcdef
authenticator = nginx
installer = None
server = https://acme-v02.api.letsencrypt.org/directory
X
echo "server { listen 80; server_name $n www.$n; }" > /etc/nginx/sites-available/$n
ln -sf ../sites-available/$n /etc/nginx/sites-enabled/$n
nginx -t -q && systemctl reload nginx
b=http://127.0.0.1:14999
mkdir -p /srv/orbital-acme
echo '{"newNonce":"B/n","newAccount":"B/a","newOrder":"B/o","revokeCert":"B/r","keyChange":"B/k"}' | sed "s|B/|$b/|g" > /srv/orbital-acme/dir
[ ! -f /run/orbital-acme.pid ] || kill $(cat /run/orbital-acme.pid) 2>/dev/null || true
setsid python3 -m http.server 14999 --bind 127.0.0.1 --directory /srv/orbital-acme >/dev/null 2>&1 </dev/null &
echo $! > /run/orbital-acme.pid
[ ! -f $d/cli.ini ] || cp $d/cli.ini $d/cli.ini.orbital-it
echo "server = $b/dir" >> $d/cli.ini
python3 - <<'P'
import json, os, josepy
from cryptography.hazmat.primitives.asymmetric import rsa
d = '/etc/letsencrypt/accounts/127.0.0.1:14999/dir/0123456789abcdef0123456789abcdef'
os.makedirs(d, mode=0o700, exist_ok=True)
json.dump({"body": {}, "uri": "http://127.0.0.1:14999/acct/1"}, open(d + '/regr.json', 'w'))
json.dump({"creation_dt": "2026-01-01T00:00:00Z", "creation_host": "x", "register_to_eff": None}, open(d + '/meta.json', 'w'))
open(d + '/private_key.json', 'w').write(josepy.JWKRSA(key=rsa.generate_private_key(65537, 2048)).json_dumps())
P
rm -rf "$t"
