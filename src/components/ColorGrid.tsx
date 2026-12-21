import { palette256 } from "../lib/palette";

const SECTIONS: [number, number, number][] = [[0, 16, 16], [16, 232, 36], [232, 256, 24]];

/** The 256-colour palette as three blocks (base, cube, greys); `value` is marked. */
export function ColorGrid({ value, onPick }: { value: string | null; onPick: (c: string) => void }) {
  const all = palette256();
  return (
    <div style={{ display: "grid", gap: 8 }}>
      {SECTIONS.map(([from, to, cols]) => (
        <div key={from} style={{ display: "grid", gridTemplateColumns: `repeat(${cols}, 1fr)`, gap: 2 }}>
          {all.slice(from, to).map((c) => (
            <button
              key={c}
              aria-label={`Colour ${c}`}
              title={c}
              onClick={() => onPick(c)}
              style={{ aspectRatio: "1", borderRadius: 3, background: c, border: value === c ? "2px solid var(--ink)" : "1px solid var(--line-soft)", padding: 0 }}
            />
          ))}
        </div>
      ))}
    </div>
  );
}
