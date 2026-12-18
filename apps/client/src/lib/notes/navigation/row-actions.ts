/**
 * A request from the explorer to open or close a row's actions, such as when a touch hold lifts the row and the finger
 * then moves on to drag it. Each request carries a new sequence number, so the same request is applied once.
 */
export interface NotesRowActionsRequest {
  open: boolean;
  sequence: number;
}
