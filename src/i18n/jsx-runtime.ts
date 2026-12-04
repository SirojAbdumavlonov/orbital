// Our components' JSX runtime (vite.config.ts points JSX here): React's own,
// with text translated on the way when another language is chosen.
import { createElement as reactCreateElement } from "react";
import * as runtime from "react/jsx-runtime";
import { translateChildren, translateProps, translating } from "./translate";

export const Fragment = runtime.Fragment;

// A rearranged sentence is still a fixed list of parts, not a keyed list.
const make = (type: any, props: any, key: any) => (Array.isArray(props?.children) ? runtime.jsxs : runtime.jsx)(type, props, key);

export function jsx(type: any, props: any, key?: any) {
  return translating() ? make(type, translateProps(type, props)!, key) : runtime.jsx(type, props, key);
}

export function jsxs(type: any, props: any, key?: any) {
  if (!translating()) return runtime.jsxs(type, props, key);
  return make(type, translateProps(type, props)!, key);
}

// Used by the compiler when a `key` follows a spread.
export function createElement(type: any, props: any, ...children: any[]) {
  if (!translating()) return reactCreateElement(type, props, ...children);
  const translated = translateProps(type, props);
  const kids = children.length > 1 ? translateChildren(children) : children.length ? translateChildren(children[0]) : undefined;
  return kids === undefined ? reactCreateElement(type, translated) : reactCreateElement(type, translated, ...(Array.isArray(kids) ? kids : [kids]));
}
