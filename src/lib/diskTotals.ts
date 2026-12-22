import type { Disk } from "./api";

/** Not the server's own space: read-only images and folders shared from another machine. */
const NOT_OWN = /^(squashfs|iso9660|nfs\d*|cifs|smb3|smbfs|fuse\.sshfs|fuse\.rclone|fuse\.s3fs)$/;

export interface DiskTotals { total: number; used: number; free: number; disks: number }

/**
 * The space the server has, over all its disks. A disk mounted in several places
 * (bind mounts, btrfs subvolumes) is counted once. Total can be more than used
 * plus free: Linux keeps some blocks back for the system.
 */
export function diskTotals(disks: Disk[]): DiskTotals {
  const seen = new Map<string, Disk>();
  for (const d of disks) {
    if (NOT_OWN.test(d.fsType) || seen.has(d.filesystem)) continue;
    seen.set(d.filesystem, d);
  }
  const out = { total: 0, used: 0, free: 0, disks: seen.size };
  for (const d of seen.values()) {
    out.total += d.totalBytes;
    out.used += d.usedBytes;
    out.free += d.availableBytes;
  }
  return out;
}
