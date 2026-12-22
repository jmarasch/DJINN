<script lang="ts">
  import { locale, t } from './i18n.svelte'
  import { api } from './api'
  import { toast } from './state.svelte'
  import type { LinkKeep, LinkedServer } from './types'

  let { link, onchange }: { link: LinkedServer; onchange: () => void } = $props()

  /** Lease times offered, in hours; null for no end. */
  const LEASES: { hours: number | null; key: string }[] = [
    { hours: 24, key: 'lk.lease_day' },
    { hours: 168, key: 'lk.lease_week' },
    { hours: 720, key: 'lk.lease_month' },
    { hours: 2160, key: 'lk.lease_3months' },
    { hours: 8760, key: 'lk.lease_year' },
    { hours: null, key: 'lk.lease_never' },
  ]
  const KEEPS: { keep: LinkKeep; key: string }[] = [
    { keep: 'never', key: 'lk.keep_never' },
    { keep: 'played', key: 'lk.keep_played' },
    { keep: 'chosen', key: 'lk.keep_chosen' },
    { keep: 'everything', key: 'lk.keep_everything' },
  ]

  function leaseName(hours: number | null): string {
    const known = LEASES.find((l) => l.hours === hours)
    return known ? t(known.key) : t('lk.lease_hours', { n: hours ?? 0 })
  }

  function size(bytes: number): string {
    const one = (n: number) => n.toLocaleString(locale.code, { maximumFractionDigits: 1 })
    return bytes >= 1e12 ? `${one(bytes / 1e12)} TB` : bytes >= 1e9 ? `${one(bytes / 1e9)} GB` : `${one(bytes / 1e6)} MB`
  }

  async function allow(allowed: boolean, hours: number | null) {
    try {
      await api.setLinkCopiesAllowed(link.id, allowed, hours)
      toast(t('common.saved'))
      onchange()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.save_failed_short'), true)
    }
  }

  /** A choice that fetches songs waits for a yes once its size is shown. */
  let asking = $state<{ keep: LinkKeep; songs: number; bytes: number; free: number | null } | null>(null)

  async function choose(keep: LinkKeep) {
    if (keep === 'chosen' || keep === 'everything') {
      try {
        asking = { keep, ...(await api.linkKeepSize(link.id, keep)) }
      } catch (e) {
        toast(e instanceof Error ? e.message : t('common.save_failed_short'), true)
      }
      return
    }
    await keepAs(keep)
  }

  async function keepAs(keep: LinkKeep) {
    try {
      await api.setLinkKeep(link.id, keep)
      toast(t('common.saved'))
      asking = null
      onchange()
    } catch (e) {
      toast(e instanceof Error ? e.message : t('common.save_failed_short'), true)
    }
  }
</script>

<div class="copies">
  <label class="switch">
    <input
      type="checkbox"
      checked={link.copies_allowed}
      onchange={(e) => allow(e.currentTarget.checked, link.lease_hours ?? 720)}
    />
    {t('lk.allow_copies', { name: link.name })}
  </label>
  {#if link.copies_allowed}
    <label class="inline small">
      {t('lk.lease')}
      <select
        value={String(link.lease_hours)}
        onchange={(e) => allow(true, e.currentTarget.value === 'null' ? null : Number(e.currentTarget.value))}
      >
        {#each LEASES as lease (lease.key)}
          <option value={String(lease.hours)}>{t(lease.key)}</option>
        {/each}
      </select>
    </label>
    <p class="small muted">{t('lk.allow_copies_note', { name: link.name })}</p>
  {/if}

  {#if link.their_copies}
    <label class="inline">
      {t('lk.keep', { name: link.name })}
      <select value={asking?.keep ?? link.keep} onchange={(e) => choose(e.currentTarget.value as LinkKeep)}>
        {#each KEEPS as k (k.keep)}
          <option value={k.keep}>{t(k.key)}</option>
        {/each}
      </select>
    </label>
    {#if asking}
      <p class="small">
        {t('lk.keep_size', { n: asking.songs, count: asking.songs.toLocaleString(locale.code), size: size(asking.bytes) })}
        {#if asking.free !== null}{t('lk.keep_free', { size: size(asking.free) })}{/if}
      </p>
      <div class="buttons">
        <button class="primary" onclick={() => asking && keepAs(asking.keep)}>{t('lk.keep_start')}</button>
        <button onclick={() => (asking = null)}>{t('common.cancel')}</button>
      </div>
    {/if}
    {#if link.keep === 'chosen'}<p class="small muted">{t('lk.keep_chosen_note')}</p>{/if}
    <p class="small muted">
      {#if link.kept > 0}
        {t('lk.kept', { n: link.kept, count: link.kept.toLocaleString(locale.code), size: size(link.kept_bytes) })}
      {/if}
      {link.their_lease_hours === null
        ? t('lk.their_lease_never', { name: link.name })
        : t('lk.their_lease', { name: link.name, time: leaseName(link.their_lease_hours) })}
    </p>
  {:else}
    <p class="small muted">{t('lk.no_copies', { name: link.name })}</p>
  {/if}
</div>

<style>
  .copies {
    display: grid;
    justify-items: start;
    align-self: stretch;
    text-align: left;
    gap: 8px;
    margin: 10px 0;
    padding-top: 10px;
    border-top: 1px solid var(--edge);
  }
  .inline {
    display: flex;
    flex-direction: row;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .inline select {
    width: auto;
  }
  .buttons {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  p {
    margin: 0;
  }
</style>
