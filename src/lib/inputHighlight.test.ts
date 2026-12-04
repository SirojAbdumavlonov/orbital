import { describe, expect, it } from "vitest";
import { promptLength, tokens } from "./inputHighlight";

const words = (c: string) => tokens(c).map((t) => `${c.slice(t.start, t.start + t.length)}:${t.kind[0]}`);

describe("typed command colours", () => {
  it("finds the command after common prompts only", () => {
    for (const p of ["alex@web-1:~$ ", "alex@web-1:/srv/my app$ ", "root@web-1:/# ", "[root@web-1 ~]# ", "web-1% ", "alex@mac ~ % ", "bash-5.1$ ", "(venv) alex@web-1:~$ ", "$ ", "# "])
      expect(promptLength(`${p}ls -la`), p).toBe(p.length);
    for (const line of ["total 48", "Password: ", "mysql> select 1", ">>> print(1)", "50% done", "price is 5$ today", "alex@web-1:~$"])
      expect(promptLength(line), line).toBe(0);
  });

  it("tells commands, options and arguments apart", () => {
    expect(words("docker ps -a")).toEqual(["docker:c", "ps:a", "-a:o"]);
    expect(words("sudo systemctl restart nginx")).toEqual(["sudo:c", "systemctl:c", "restart:a", "nginx:a"]);
    expect(words("cat a.log | grep 'a | b' > out && ls")).toEqual(["cat:c", "a.log:a", "grep:c", "'a | b':a", "out:a", "ls:c"]);
    expect(words("LANG=C sort -n")).toEqual(["LANG=C:a", "sort:c", "-n:o"]);
  });
});
