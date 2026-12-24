import { describe, expect, it } from "vitest";
import { failedText } from "./cronFailures";
import { keyLabel } from "./serverWatch";

describe("failed cron jobs", () => {
  it("says what an exit code means", () => {
    expect(failedText("exit 3")).toBe("exit 3");
    expect(failedText("exit 127")).toBe("exit 127, command not found");
    expect(failedText("signal 15")).toBe("stopped by signal 15");
  });
  it("names the job in the list of ignored problems", () => {
    expect(keyLabel("cron:deploy: /usr/local/bin/backup.sh")).toBe("Cron job of deploy: /usr/local/bin/backup.sh");
  });
});
