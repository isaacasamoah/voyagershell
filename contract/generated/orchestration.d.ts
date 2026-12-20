export type Line = string;
export type StateWord = string;

/**
 * How this person's Fleets coordinate. A missing file or section means the plain default, and the app never writes one out.
 */
export interface Orchestration {
  /**
   * The state words a Fleet may show, in the order the person works through them. Without this list any word of 1 to 32 characters works.
   */
  states?: State[] | null;
}
export interface State {
  /**
   * What the word means, in one line.
   */
  means: Line;
  /**
   * When to set the word, in one line.
   */
  when: Line;
  /**
   * The word the Fleet's tab shows.
   */
  word: StateWord;
}
