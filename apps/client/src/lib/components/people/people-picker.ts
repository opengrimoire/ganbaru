/** The texts a people picker shows, which name what it edits and where its people come from. */
export interface PeoplePickerText {
  /** The name of what the picker edits, as its menu label. */
  label: string;
  /** Shown on a detail row with nobody named. */
  none: string;
  /** The accessible label of a trigger with nobody named. */
  noneLabel: string;
  /** The accessible label of a trigger naming `names`, a localized list. */
  holders: (names: string) => string;
  changeFailed: string;
  /** Shown when the native guard refused a person or agent the record cannot name. */
  notAllowed: string;
  /** The trigger's label while the people it names are still being read. */
  loadingPeople: string;
  /** The trigger's label when the people it names could not be read. */
  peopleFailed: string;
  noEditAccess: string;
  noIdentity: string;
  /** Shown while the record does not exist yet. */
  saveFirst: string;
  /** The picker's label while its candidates load. */
  loading: string;
  /** The failures of the reads candidates come from. */
  readFailed: string;
  identityFailed: string;
  agentsFailed: string;
  /** The heading, detail, input label, and remove label of people named by a typed name. */
  outsidePeople: string;
  outsidePerson: string;
  addOutsidePerson: string;
  removeOutsidePerson: (name: string) => string;
}
