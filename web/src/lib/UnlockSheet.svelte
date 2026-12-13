<script lang="ts">
  // Asks for the admin's password (and a two-step code at the strictest
  // level, for admins who have two-step) to open the protected areas, or,
  // with `confirm`, to confirm one dangerous action again.
  import { t } from './i18n.svelte'
  import Sheet from './Sheet.svelte'
  import UnlockForm from './UnlockForm.svelte'

  let {
    confirm = false,
    onopened,
    onclose,
  }: { confirm?: boolean; onopened: () => void; onclose: () => void } = $props()
</script>

<Sheet title={confirm ? t('us.confirm_title') : t('us.title')} {onclose} above>
  <UnlockForm {onopened} {confirm} note={confirm ? t('us.confirm_note') : t('us.note')} />
</Sheet>
