import { create } from "zustand";
import { applyOrder, moveWithin } from "./serverOrder";

// Home's summary cards: which are shown and in what order, on this computer.

const KEY = "orbital.homeCards";
export const HOME_CARDS = ["attention", "updates", "certificates", "uptime", "changes"] as const;
export type HomeCard = (typeof HOME_CARDS)[number];

export interface Cards { order: HomeCard[]; hidden: HomeCard[] }

/** What was saved, whatever it is: only cards that exist. Pure; tested. */
export function readCards(raw: string | null): Cards {
  const known = (v: unknown) => (Array.isArray(v) ? HOME_CARDS.filter((c) => v.includes(c)).sort((a, b) => v.indexOf(a) - v.indexOf(b)) : []);
  try {
    const v = JSON.parse(raw ?? "{}") as Partial<Record<keyof Cards, unknown>> | null;
    return { order: known(v?.order), hidden: known(v?.hidden) };
  } catch { return { order: [], hidden: [] }; }
}

/** Every card in your order; one added by a later version comes last. Pure; tested. */
export const orderedCards = (order: HomeCard[]): HomeCard[] => applyOrder(HOME_CARDS.map((id) => ({ id })), order).map((c) => c.id);

interface State extends Cards {
  move: (card: HomeCard, over: HomeCard, after: boolean) => void;
  toggle: (card: HomeCard) => void;
  reset: () => void;
}

const load = (): Cards => { try { return readCards(localStorage.getItem(KEY)); } catch { return { order: [], hidden: [] }; } };

export const useHomeCards = create<State>((set, get) => {
  const save = (c: Partial<Cards>) => {
    set(c);
    const { order, hidden } = get();
    try { localStorage.setItem(KEY, JSON.stringify({ order, hidden })); } catch { /* private mode */ }
  };
  return {
    ...load(),
    move: (card, over, after) => save({ order: moveWithin(orderedCards(get().order), card, over, after) as HomeCard[] }),
    toggle: (card) => save({ hidden: get().hidden.includes(card) ? get().hidden.filter((c) => c !== card) : [...get().hidden, card] }),
    reset: () => save({ order: [], hidden: [] }),
  };
});
