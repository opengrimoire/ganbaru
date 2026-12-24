<!--
  @component
  The `@` and `#` reference picker listbox floated over a Chat composer. The caller owns the trigger,
  the candidates, and keyboard navigation; this renders the grouped options and reports hover and choice.
-->
<script lang="ts">
  import FileIcon from "@lucide/svelte/icons/file";
  import FileText from "@lucide/svelte/icons/file-text";
  import Folder from "@lucide/svelte/icons/folder";
  import GitBranch from "@lucide/svelte/icons/git-branch";
  import Hash from "@lucide/svelte/icons/hash";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import { agentLabel } from "$lib/chat/agents/agent-model";
  import {
    candidateIsDisabled,
    groupReferenceCandidates,
    type ReferenceCandidate,
  } from "$lib/chat/composer/reference-candidates";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import ChatParticipantAvatar from "$lib/components/chat/identity/ChatParticipantAvatar.svelte";
  import LocalPersonAvatar from "$lib/components/contacts/LocalPersonAvatar.svelte";
  import PersonAvatar from "$lib/components/contacts/PersonAvatar.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import { keyHue } from "$lib/components/sharing/person-color";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { useChat } from "$lib/stores/chat.svelte";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { chatReferencePickerPosition } from "./reference-picker-position";

  let {
    element = $bindable(null),
    composer,
    id,
    optionIdPrefix,
    label,
    entries,
    selectedIndex,
    loading,
    error = null,
    onRetry,
    onHighlight,
    onChoose,
  }: {
    /** The listbox element, bound so the caller can tell clicks inside it from clicks outside. */
    element?: HTMLDivElement | null;
    /** The composer the picker floats over. */
    composer: HTMLElement | null;
    /** The listbox id the editor names in `aria-controls`. */
    id: string;
    /** The prefix of each option id, followed by its flat index, for `aria-activedescendant`. */
    optionIdPrefix: string;
    /** The listbox's accessible name. */
    label: string;
    entries: readonly ReferenceCandidate[];
    selectedIndex: number;
    loading: boolean;
    /** Why the candidates could not be read, shown in place of them with a retry. */
    error?: string | null;
    onRetry?: () => unknown;
    onHighlight: (index: number) => void;
    onChoose: (candidate: ReferenceCandidate) => void;
  } = $props();

  const { t } = getLocalization();
  const chat = useChat();

  /** The name a candidate shows; an agent whose model is gone says so here, not in the message that mentions it. */
  function candidateName(candidate: ReferenceCandidate): string {
    if (candidate.kind !== "participant") return candidate.label;
    return agentLabel(t, { id: candidate.participant.id, displayName: candidate.label }, chat.agentsWithoutModel);
  }
  const groups = $derived(groupReferenceCandidates(entries));
  let scroll = $state<HTMLDivElement | null>(null);

  $effect(() => {
    void entries;
    if (!element) return;
    const index = selectedIndex;
    element.querySelector<HTMLElement>(`[data-reference-index="${index}"]`)?.scrollIntoView({ block: "nearest" });
  });
</script>

<div bind:this={element} use:chatReferencePickerPosition={{ composer, scrollArea: () => scroll, contentKey: [loading, error, entries] }} {id} class="reference-picker surface-floating" data-app-floating-surface role="listbox" aria-label={label}>
  <div bind:this={scroll} class="reference-picker-scroll surface-floating-body" use:scrollEdgeFadeAction>
    {#if error !== null}<Notice message={error} {onRetry} copy={false} />
    {:else if loading}<Loading layout="rows" rows={3} />
    {:else if entries.length === 0}<p>{t("chat.organization.noReferenceResults")}</p>
    {:else}
      {#each groups as group, groupIndex (group.label)}
        <div role="group" aria-labelledby={`${id}-group-${groupIndex}`}>
          <div id={`${id}-group-${groupIndex}`} class="picker-group menu-label">{group.label}</div>
          {#each group.entries as entry (entry.candidate.key)}
            {@const candidate = entry.candidate}
            {@const index = entry.index}
            <button id={`${optionIdPrefix}${index}`} data-reference-index={index} type="button" role="option" tabindex="-1" aria-selected={selectedIndex === index} disabled={candidateIsDisabled(candidate)} class="menu-item" data-highlighted={selectedIndex === index ? "" : undefined} onpointerenter={() => { if (!candidateIsDisabled(candidate)) onHighlight(index); }} onpointerdown={(event) => event.preventDefault()} onclick={() => onChoose(candidate)}>
              <span class="candidate-icon">
                {#if candidate.kind === "participant"}<ChatParticipantAvatar participant={candidate.participant} agent={candidate.agent ?? undefined} size={28} />
                {:else if candidate.kind === "person"}{#if candidate.isSelf}<LocalPersonAvatar size={28} />{:else if candidate.personKey !== null}<SharePersonAvatar personKey={candidate.personKey} name={candidate.label} hue={candidate.hue ?? keyHue(candidate.personKey)} size={28} />{:else}<PersonAvatar displayName={candidate.label} color={0} size={28} />{/if}
                {:else if candidate.kind === "channel"}<Hash size={15} />
                {:else if candidate.kind === "task"}<ListChecks size={15} />
                {:else if candidate.kind === "notesPage"}<FileText size={15} />
                {:else if candidate.kind === "workingFolder"}<Folder size={15} />
                {:else if candidate.kind === "workspacePath"}{#if candidate.path.kind === "directory"}<Folder size={15} />{:else}<FileIcon size={15} />{/if}
                {:else}<GitBranch size={15} />{/if}
              </span>
              <span class="candidate-copy"><strong>{candidateName(candidate)}</strong><small>{candidate.description}</small></span>
            </button>
          {/each}
        </div>
      {/each}
    {/if}
  </div>
</div>

<style>
  .reference-picker { z-index:100; display:flex; flex-direction:column; overflow:hidden; }
  .reference-picker-scroll { min-height:0; flex:1 1 auto; overflow-y:auto; }
  .reference-picker-scroll > p { padding:0.5rem; color:var(--muted-foreground); font-size:var(--panel-detail-font-size); }
  .picker-group { position:sticky; top:calc(-1 * var(--floating-padding)); z-index:1; background:var(--popover); }
  .candidate-icon { display:grid; width:2rem; flex:0 0 auto; place-items:center; color:var(--muted-foreground); }
  .candidate-copy { display:grid; min-width:0; flex:1 1 0%; }
  .reference-picker strong,.reference-picker small { overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }.reference-picker strong { font-weight:500; }.reference-picker small { color:var(--muted-foreground); font-size:var(--panel-detail-font-size); }
</style>
