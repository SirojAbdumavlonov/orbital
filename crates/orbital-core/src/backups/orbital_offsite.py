#!/usr/bin/env python3
# Written by Orbital (Backups). Copies one backup file to S3-compatible storage
# and keeps only the newest ones there. Standard library only.
#   orbital_offsite.py CONFIG FILE
# CONFIG (root only, 0600): endpoint, https, region, pathStyle, bucket, prefix,
# accessKey, secretKey, job, keep.
import datetime, hashlib, hmac, http.client, json, os, re, sys, urllib.parse
import xml.etree.ElementTree as ET

LIMIT = 5 * 1024 ** 3  # one PUT


def enc(s, safe=""):
    return urllib.parse.quote(s, safe="-_.~" + safe)


def sign(method, host, path, query, headers, payload, region, access, secret, when):
    h = dict(headers, host=host)
    h["x-amz-content-sha256"] = payload
    h["x-amz-date"] = when
    names = sorted(h)
    signed = ";".join(names)
    q = "&".join("%s=%s" % p for p in sorted((enc(k), enc(v)) for k, v in query))
    canonical = "\n".join([method, path, q, "".join("%s:%s\n" % (n, h[n].strip()) for n in names), signed, payload])
    date = when[:8]
    scope = "%s/%s/s3/aws4_request" % (date, region)
    to_sign = "\n".join(["AWS4-HMAC-SHA256", when, scope, hashlib.sha256(canonical.encode()).hexdigest()])
    key = ("AWS4" + secret).encode()
    for part in (date, region, "s3", "aws4_request"):
        key = hmac.new(key, part.encode(), hashlib.sha256).digest()
    signature = hmac.new(key, to_sign.encode(), hashlib.sha256).hexdigest()
    del h["host"]
    h["authorization"] = "AWS4-HMAC-SHA256 Credential=%s/%s, SignedHeaders=%s, Signature=%s" % (access, scope, signed, signature)
    return h


def request(c, method, key, query=(), body=None, length=None):
    host = c["endpoint"]
    bucket = c["bucket"]
    if c.get("pathStyle"):
        path = "/" + bucket + ("/" + enc(key, "/") if key else "")
    else:
        host = bucket + "." + host
        path = "/" + enc(key, "/")
    when = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    headers = {} if length is None else {"content-length": str(length)}
    signed = sign(method, host, path, query, headers, "UNSIGNED-PAYLOAD", c["region"], c["accessKey"], c["secretKey"], when)
    conn = (http.client.HTTPSConnection if c.get("https", True) else http.client.HTTPConnection)(host, timeout=120)
    url = path
    if query:
        url += "?" + "&".join("%s=%s" % (enc(k), enc(v)) for k, v in query)
    try:
        conn.request(method, url, body=body, headers=signed)
        r = conn.getresponse()
        data = r.read()
    finally:
        conn.close()
    if r.status >= 300:
        words = re.search(rb"<Message>(.*?)</Message>", data, re.S)
        raise SystemExit("the storage refused (%s %s)" % (r.status, words.group(1).decode("utf-8", "replace") if words else r.reason))
    return data


def listed(c, start):
    keys, token = [], None
    while True:
        query = [("list-type", "2"), ("prefix", start)]
        if token:
            query.append(("continuation-token", token))
        root = ET.fromstring(request(c, "GET", "", query))
        token = None
        for node in root.iter():
            tag = node.tag.rsplit("}", 1)[-1]
            if tag == "Key":
                keys.append(node.text or "")
            elif tag == "NextContinuationToken":
                token = node.text
        if not token:
            return keys


def old_ones(keys, start, keep):
    """This job's copies beyond the newest `keep`. Names carry the time, so they sort by it."""
    ours = re.compile(re.escape(start) + r"\d{8}-\d{6}\.[a-z.]+$")
    return sorted((k for k in keys if ours.match(k)), reverse=True)[keep:]


def main(config, file):
    with open(config) as f:
        c = json.load(f)
    size = os.path.getsize(file)
    if size > LIMIT:
        raise SystemExit("the backup is over 5 GB, too large to copy in one piece")
    prefix = c.get("prefix", "").strip("/")
    prefix = prefix + "/" if prefix else ""
    with open(file, "rb") as body:
        request(c, "PUT", prefix + os.path.basename(file), body=body, length=size)
    try:
        start = prefix + c["job"] + "-"
        for key in old_ones(listed(c, start), start, int(c["keep"])):
            request(c, "DELETE", key)
    except (SystemExit, OSError, ET.ParseError) as e:
        # A key that may only add files is fine: the copy is there.
        print("copied; old copies weren't removed: %s" % e, file=sys.stderr)


def selftest():
    import tempfile, threading
    from http.server import BaseHTTPRequestHandler, HTTPServer
    # AWS's published example (GET object with a Range header).
    h = sign("GET", "examplebucket.s3.amazonaws.com", "/test.txt", [], {"range": "bytes=0-9"},
             hashlib.sha256(b"").hexdigest(), "us-east-1", "AKIAIOSFODNN7EXAMPLE",
             "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY", "20130524T000000Z")
    assert h["authorization"].endswith("f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"), h
    start = "srv/db-"
    keys = [start + "2026010%d-000000.dump" % i for i in (1, 3, 2)] + [start + "old-20260101-000000.dump", "srv/notes.txt"]
    assert old_ones(keys, start, 2) == [start + "20260101-000000.dump"]
    store = {"b/srv/db-20200101-000000.dump": b"old"}

    class Fake(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def reply(self, body=b""):
            self.send_response(200)
            self.send_header("content-length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_PUT(self):
            assert self.headers["authorization"].startswith("AWS4-HMAC-SHA256 ")
            store[self.path[1:]] = self.rfile.read(int(self.headers["content-length"]))
            self.reply()

        def do_GET(self):
            self.reply(("<R>%s</R>" % "".join("<Contents><Key>%s</Key></Contents>" % k[2:] for k in store)).encode())

        def do_DELETE(self):
            del store[self.path[1:]]
            self.reply()

    server = HTTPServer(("127.0.0.1", 0), Fake)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    with tempfile.TemporaryDirectory() as d:
        conf, file = os.path.join(d, "c.json"), os.path.join(d, "db-20260102-030405.dump")
        with open(file, "wb") as f:
            f.write(b"data")
        with open(conf, "w") as f:
            json.dump({"endpoint": "127.0.0.1:%d" % server.server_port, "https": False, "region": "auto", "pathStyle": True,
                       "bucket": "b", "prefix": "/srv/", "accessKey": "k", "secretKey": "s", "job": "db", "keep": 1}, f)
        main(conf, file)
    server.shutdown()
    assert store == {"b/srv/db-20260102-030405.dump": b"data"}, store
    print("ok")


if __name__ == "__main__":
    if sys.argv[1:] == ["selftest"]:
        selftest()
    elif len(sys.argv) == 3:
        main(sys.argv[1], sys.argv[2])
    else:
        raise SystemExit("usage: orbital_offsite.py CONFIG FILE")
