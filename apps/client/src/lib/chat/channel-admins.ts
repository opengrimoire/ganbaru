import type { ChannelPerson, ChannelSuccessor, ScopeAccess, ScopeMember, SoleAdminChannel } from "$lib/api/collaboration";

/** A person of a private channel as its dialog lists them. */
export interface ChannelPersonRow {
  personKey: string;
  /** Absent for a person no source names, so the dialog supplies the localized text. */
  name: string | null;
  hue: number;
  admin: boolean;
  /** Whether the viewer may make the person an admin or take admin away: never for the owner or the viewer. */
  canChangeAdmin: boolean;
  /** Whether the viewer may remove the person from the channel. */
  canRemove: boolean;
}

/** What a private channel's dialog shows about its people and admins. */
export interface ChannelAdminView {
  /** The other active people of the channel, in the order Rust returns them. */
  people: ChannelPersonRow[];
  viewerIsAdmin: boolean;
  /** Whether nobody can be added or removed because no admin remains to take the channel over. */
  frozen: boolean;
  /** Whether the viewer must name another admin before leaving. */
  leaveNeedsSuccessor: boolean;
  /** The people the viewer may name as the next admin when leaving. */
  successors: ChannelPersonRow[];
}

function isActive(member: ScopeMember): boolean {
  return member.status === "active";
}

/** Whether the member administers the channel: an admin who never loses access may also take the channel over. */
function takesOver(member: ScopeMember): boolean {
  return isActive(member) && member.channelAdmin && member.accessEndsAt === null;
}

/**
 * The admin view of a private channel's access, mirroring the Rust rules: admins change admins and remove people
 * unless the channel is frozen, and the last admin who could take the channel over names another before leaving.
 *
 * @param access The channel's access read.
 * @returns The view, or null when the access is not a shared private channel.
 */
export function channelAdminView(access: ScopeAccess): ChannelAdminView | null {
  if (access.sharing !== "shared" || !access.restricted || !access.isChild) return null;
  const viewer = access.members.find((member) => member.isSelf && isActive(member));
  if (!viewer) return null;
  const viewerIsAdmin = viewer.channelAdmin;
  const manages = viewerIsAdmin && !access.channelFrozen;
  const people = access.members
    .filter((member) => !member.isSelf && isActive(member))
    .map((member): ChannelPersonRow => ({
      personKey: member.personKey,
      name: member.name,
      hue: member.hue,
      admin: member.channelAdmin,
      canChangeAdmin: manages && member.source !== "owner",
      canRemove: manages && member.source !== "owner",
    }));
  const otherSuccessor = access.members.some((member) => !member.isSelf && takesOver(member));
  return {
    people,
    viewerIsAdmin,
    frozen: access.channelFrozen,
    leaveNeedsSuccessor: viewerIsAdmin && !otherSuccessor,
    successors: viewerIsAdmin ? people : [],
  };
}

/** The successor picked for each private channel of a project leave, by channel id. */
export type SuccessorPicks = Readonly<Record<string, string>>;

/**
 * The people a blocking channel's last admin may name: its own people first, then the project members it does not list.
 *
 * @param blocker A private channel whose last admin is the viewer.
 * @returns The people, in that order.
 */
export function successorOptions(blocker: SoleAdminChannel): ChannelPerson[] {
  return [...blocker.people, ...blocker.candidates];
}

/**
 * The successors a project leave sends: one per blocking channel, each a person that channel lists or a project member
 * it may add.
 *
 * @param blockers The private channels whose last admin is the viewer.
 * @param picks The person picked per channel id.
 * @returns The successors, or null while some channel has no valid pick.
 */
export function successorsForLeave(blockers: readonly SoleAdminChannel[], picks: SuccessorPicks): ChannelSuccessor[] | null {
  const successors: ChannelSuccessor[] = [];
  for (const blocker of blockers) {
    const personKey = picks[blocker.channelId];
    if (personKey === undefined || !successorOptions(blocker).some((person) => person.personKey === personKey)) return null;
    successors.push({ channelId: blocker.channelId, personKey });
  }
  return successors;
}

/**
 * Whether a project leave cannot go on at all: some channel the viewer is the last admin of has nobody to name, inside it or in the project.
 *
 * @param blockers The private channels whose last admin is the viewer.
 * @returns The channels with nobody to name.
 */
export function channelsWithoutSuccessors(blockers: readonly SoleAdminChannel[]): SoleAdminChannel[] {
  return blockers.filter((blocker) => successorOptions(blocker).length === 0);
}

/**
 * The project members a private channel's last admin may add as the next admin when nobody else is in the channel,
 * mirroring the Rust rules: active people other than the viewer whose project access never ends, whom the channel does
 * not list and the viewer has not blocked.
 *
 * @param project The members of the channel's project.
 * @param listed The keys of the people the channel lists.
 * @param blockedKeys The keys of the people the viewer blocked.
 * @returns The candidates, in the order the project lists them.
 */
export function adminCandidates(project: readonly ScopeMember[], listed: ReadonlySet<string>, blockedKeys: ReadonlySet<string>): ChannelPerson[] {
  return project
    .filter((member) => isActive(member) && !member.isSelf && member.accessEndsAt === null && !listed.has(member.personKey) && !blockedKeys.has(member.personKey))
    .map((member) => ({ personKey: member.personKey, name: member.name }));
}
