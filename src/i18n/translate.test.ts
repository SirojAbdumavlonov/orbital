import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { setDictionary, tr, translateChildren, translateProps } from "./translate";

describe("translating on the way to the screen", () => {
  beforeAll(() => setDictionary({ "{0} update{1}": "{0} обновл.{1}", "{0} ago": "{0} назад", "{0} As {1}": "{0} От {1}", Save: "Сохранить", root: "root-ru", "Update {0} chosen": "Обновить выбранные: {0}", "Open a shell on {0}": "Открыть оболочку на {0}", "Run {0} now": "Запустить {0} сейчас" }));
  afterAll(() => setDictionary(null));

  it("translates whole strings and keeps the spaces around them", () => {
    expect(tr("Save")).toBe("Сохранить");
    expect(tr(" Save ")).toBe(" Сохранить ");
    expect(tr("Update 3 chosen")).toBe("Обновить выбранные: 3");
    expect(tr("something else")).toBe("something else");
  });
  it("reads an element's children as one sentence and keeps elements in place", () => {
    const b = { element: "b" };
    expect(translateChildren(["Open a shell on ", b])).toEqual(["Открыть оболочку на ", b, ""]);
    expect(translateChildren(["Update ", 2, " chosen"])).toEqual(["Обновить выбранные: 2"]);
    expect(translateChildren([b, " Save"])).toEqual([b, " Сохранить"]);
    expect(translateChildren([false, "Save"])).toEqual(["Сохранить"]);
  });
  it("doesn't take a name for a count", () => {
    expect(tr("3 updates")).toBe("3 обновл.s");
    expect(tr("2 d ago")).toBe("2 d назад");
    expect(tr("Automatic security updates")).toBe("Automatic security updates");
  });
  it("uses very short patterns only for sentences with an element", () => {
    const icon = { element: "icon" };
    expect(translateChildren([icon, " As ", "deploy"])).toEqual(["", icon, " От deploy"]);
    expect(tr("x As y")).toBe("x As y");
  });
  it("leaves code and paths alone and records the English", () => {
    expect(translateProps("code", { children: "Save" })).toEqual({ children: "Save" });
    expect(translateProps("td", { className: "mono", children: "Save" })).toEqual({ className: "mono", children: "Save" });
    expect(translateProps("h3", { children: "Save", title: "Save" })).toEqual({ children: "Сохранить", title: "Сохранить", "data-en": "Save" });
    // A component's title is translated where the component draws it.
    const Row = () => null;
    expect(translateProps(Row, { title: "Save", placeholder: "Save" })).toEqual({ title: "Save", placeholder: "Сохранить" });
  });
});

import ru from "./ru.json";
import uz from "./uz.json";

describe("the dictionaries", () => {
  const holes = (s: string) => (s.match(/\{\d\}/g) ?? []).sort().join("");
  it("keep every blank, in both languages", () => {
    for (const [name, d] of [["ru", ru], ["uz", uz]] as const)
      for (const [en, to] of Object.entries(d as Record<string, string>)) expect(holes(to), `${name}: ${en}`).toBe(holes(en));
  });
  it("cover the same texts", () => {
    expect(Object.keys(uz)).toEqual(Object.keys(ru));
  });
  it("leave names people give their own things alone", () => {
    for (const word of ["Production", "Staging", "Storage"]) expect(word in ru || word in uz).toBe(false);
  });
});
