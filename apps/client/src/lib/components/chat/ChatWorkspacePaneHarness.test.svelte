<script lang="ts">
  import { provideWorkspacePaneShown } from "$lib/workspace-tabs/pane-shown";
  import ChatWorkspace from "./ChatWorkspace.svelte";

  /** Renders Chat in a pane that starts hidden, as a kept view does, until the test shows it. */
  let shown = $state(false);
  provideWorkspacePaneShown(() => shown);

  /** Puts the pane on screen. */
  export function show(): void {
    shown = true;
  }

  /** Takes the pane off screen and keeps it mounted. */
  export function hide(): void {
    shown = false;
  }
</script>

<ChatWorkspace />
