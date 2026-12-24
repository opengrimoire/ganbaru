<script lang="ts">
  import { providerIcon } from "$lib/chat/provider-icons";
  import ChatIconTile from "./ChatIconTile.svelte";
  import ChatProviderIcon from "./ChatProviderIcon.svelte";

  let {
    familyId,
    label,
    size = 36,
  }: {
    familyId: string;
    label: string;
    size?: number;
  } = $props();

  const tile = $derived(providerIcon(familyId)?.tile);
</script>

<ChatIconTile class="model-avatar" {size} {label} background={tile?.background}>
  <ChatProviderIcon
    familyId={familyId}
    {label}
    monochromeColor="#000000"
    colorOverride={tile?.logo}
    size={Math.round(size * 0.58)}
  />
</ChatIconTile>
