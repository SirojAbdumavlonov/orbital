/** A short, plain reason for a failed `nginx -t` / `nginx -T`, picked from its output. Null when nothing matches. */
export function nginxHint(output: string): string | null {
  const o = output ?? "";
  if (/permission denied|operation not permitted/i.test(o)) {
    return "This user isn't allowed to read nginx's configuration or files. Sign in as root, or give this user sudo permission and turn on admin access for this server (Edit server → Advanced), then refresh.";
  }
  if (/address already in use|bind\(\) to .* failed/i.test(o)) {
    return "Another program already uses a port that nginx is set to listen on. Stop that program or change the port in the site's file.";
  }
  if (/cannot load certificate|ssl_certificate|\.pem.*(no such file|failed)|BIO_new_file/i.test(o)) {
    return "A certificate file that a site points to is missing or unreadable. Renew or reissue the certificate, or remove the site's HTTPS lines.";
  }
  if (/unknown directive|unexpected|invalid (parameter|value|number)|directive .* is not terminated|missing ";"|unknown "[^"]*" variable|duplicate (location|upstream|default)/i.test(o)) {
    return "There is a mistake in one of the configuration files. The file and line are shown below.";
  }
  if (/no such file or directory|open\(\) .* failed \(2:/i.test(o)) {
    return "A file the configuration refers to doesn't exist. The missing path is shown below.";
  }
  if (/command not found|not found: nginx|nginx: not found/i.test(o)) {
    return "nginx isn't installed on this server, or isn't on this user's path.";
  }
  return null;
}
