// The development build's entry to the same runtime.
import * as dev from "react/jsx-dev-runtime";
import { translateProps, translating } from "./translate";

export const Fragment = dev.Fragment;
export { createElement } from "./jsx-runtime";

export function jsxDEV(type: any, props: any, key: any, isStatic: boolean, source?: any, self?: any) {
  if (!translating()) return dev.jsxDEV(type, props, key, isStatic, source, self);
  const next = translateProps(type, props)!;
  return dev.jsxDEV(type, next, key, next === props ? isStatic : Array.isArray(next.children), source, self);
}
