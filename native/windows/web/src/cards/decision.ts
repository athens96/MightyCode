import type { Card } from './types';

export function firstDecision(cards: readonly Card[] = []) {
  return cards.find((card) => card.kind === 'permission' || card.kind === 'questionnaire' || card.kind === 'plan' || card.kind === 'antigravity');
}

export type Decision = NonNullable<ReturnType<typeof firstDecision>>;

export function decisionId(card: Decision) {
  return card.kind === 'antigravity' ? card.cardId : card.requestId;
}
