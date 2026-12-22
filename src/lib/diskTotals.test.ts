import { expect, it } from "vitest";
import { diskTotals } from "./diskTotals";

const disk = (filesystem: string, mount: string, total: number, used: number, free: number, fsType = "ext4") =>
  ({ filesystem, fsType, mount, totalBytes: total, usedBytes: used, availableBytes: free, usedPercent: 0 });

it("adds up the server's own disks, each once", () => {
  const t = diskTotals([
    disk("/dev/sda1", "/", 100, 40, 55),
    disk("/dev/sdb1", "/data", 200, 50, 140),
    disk("/dev/sda1", "/var/bind", 100, 40, 55),
    disk("/dev/loop0", "/snap/core", 60, 60, 0, "squashfs"),
    disk("nas:/share", "/mnt/nas", 900, 100, 800, "nfs4"),
  ]);
  expect(t).toEqual({ total: 300, used: 90, free: 195, disks: 2 });
});

it("is empty when there are no disks", () => {
  expect(diskTotals([])).toEqual({ total: 0, used: 0, free: 0, disks: 0 });
});
