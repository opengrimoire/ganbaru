<script lang="ts">
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { ProjectView } from "$lib/projects/types";
  import { isProjectTaskViewType } from "$lib/projects/views";
  import { projectViewLabel } from "./sidebar/project-view-presentation";

  /** Confirms removing a project view, saying what the removal keeps for its view type. */
  let {
    view,
    onConfirm,
    onCancel,
  }: {
    view: ProjectView;
    onConfirm: () => void;
    onCancel: () => void;
  } = $props();

  const { t } = getLocalization();
</script>

<ConfirmDialog
  title={t("projects.sidebar.removeViewTitle", projectViewLabel(t, view))}
  message={isProjectTaskViewType(view.viewType)
    ? t("projects.sidebar.removeTaskViewMessage")
    : t("projects.sidebar.removeHostedViewMessage")}
  confirmLabel={t("projects.sidebar.removeViewConfirm")}
  cancelLabel={t("common.cancel")}
  {onConfirm}
  {onCancel}
/>
