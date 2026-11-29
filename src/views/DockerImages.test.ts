import { describe, expect, it } from "vitest";
import { DockerImage, DockerStorage } from "../lib/api";
import { danglingBytes, uniqueBytes, unusedBytes } from "./DockerImages";

const img = (id: string, reference: string | null, size: number, usedBy: string[] = []): DockerImage => ({ id, reference, size, created: "", usedBy, running: false });

describe("image totals", () => {
  const st: DockerStorage = {
    installed: true,
    buildCache: null,
    error: null,
    volumes: [],
    images: [
      img("sha256:a", "app:1", 100, ["web"]),
      img("sha256:a", "app:latest", 100),
      img("sha256:b", null, 40),
      img("sha256:c", "redis:7", 60),
    ],
  };
  it("counts an image with two tags once", () => {
    expect(uniqueBytes(st.images)).toBe(200);
  });
  it("leaves out images a container uses, under any tag", () => {
    expect(unusedBytes(st)).toBe(100);
    expect(danglingBytes(st)).toBe(40);
  });
});
