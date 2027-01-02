<script lang="ts">
  import { api } from './api'
  import { toast } from './state.svelte'
  import { t } from './i18n.svelte'
  import type { GoTaste, SmartPlaySettings } from './types'

  let settings = $state<SmartPlaySettings | null>(null)
  let mood = $state<{ on: boolean; strength: number } | null>(null)
  let taste = $state<GoTaste | null>(null)

  $effect(() => {
    load().catch((e) => toast(e.message, true))
  })

  async function load() {
    const data = await api.smartPlay()
    settings = { smart_play: data.smart_play, smart_playlists: data.smart_playlists, strength: data.strength }
    mood = data.mood
    taste = await api.goTaste()
  }

  let tasteTimer: ReturnType<typeof setTimeout>
  function saveTaste() {
    clearTimeout(tasteTimer)
    tasteTimer = setTimeout(async () => {
      if (!taste) return
      try {
        await api.saveGoTaste(taste)
      } catch (e) {
        toast(e instanceof Error ? e.message : t('common.save_failed_short'), true)
      }
    }, 200)
  }

  let moodTimer: ReturnType<typeof setTimeout>
  function saveMood() {
    clearTimeout(moodTimer)
    moodTimer = setTimeout(async () => {
      if (!mood) return
      try {
        await api.saveMoodSettings(mood)
      } catch (e) {
        toast(e instanceof Error ? e.message : t('common.save_failed_short'), true)
      }
    }, 200)
  }

  let timer: ReturnType<typeof setTimeout>
  function save() {
    clearTimeout(timer)
    timer = setTimeout(async () => {
      if (!settings) return
      try {
        await api.saveSmartPlay(settings)
      } catch (e) {
        toast(e instanceof Error ? e.message : t('common.save_failed_short'), true)
      }
    }, 200)
  }

  const strengthLabel = (n: number) =>
    n === 0 ? t('out.off') : n < 40 ? t('sp.gentle') : n < 75 ? t('sp.medium') : t('sp.strong')
</script>

{#if settings}
  <section class="card" data-advanced>
    <h2>{t('sp.title')}</h2>
    <p class="small muted">
      {t('sp.intro')}
    </p>
    <label class="switch">
      <input type="checkbox" bind:checked={settings.smart_play} onchange={save} />
      {t('sp.learn')}
    </label>
    <label class="switch">
      <input type="checkbox" bind:checked={settings.smart_playlists} onchange={save} disabled={!settings.smart_play} />
      {t('sp.playlists')}
    </label>
    <label class="slider">
      <span class="row-label">
        {t('sp.strength')} <span class="muted">{strengthLabel(settings.strength)} ({settings.strength}%)</span>
      </span>
      <input
        type="range"
        min="0"
        max="100"
        step="5"
        bind:value={settings.strength}
        oninput={save}
        disabled={!settings.smart_play}
      />
    </label>
  </section>

  {#if mood}
    <section class="card">
      <h2>{t('sp.mood')}</h2>
      <p class="small muted">
        {t('sp.mood_note')}
      </p>
      <label class="switch">
        <input type="checkbox" bind:checked={mood.on} onchange={saveMood} />
        {t('sp.mood_on')}
      </label>
      <label class="slider" data-advanced>
        <span class="row-label">
          {t('sp.mood_strength')} <span class="muted">{strengthLabel(mood.strength)} ({mood.strength}%)</span>
        </span>
        <input type="range" min="0" max="100" step="5" bind:value={mood.strength} oninput={saveMood} disabled={!mood.on} />
      </label>
    </section>
  {/if}

  {#if taste}
    <section class="card">
      <h2>{t('sp.taste')}</h2>
      <p class="small muted">{t('sp.taste_note')}</p>
      <label class="slider">
        <span class="row-label">
          {t('sp.taste_strength')} <span class="muted">{taste.strength === 0 ? t('out.off') : `${taste.strength}%`}</span>
        </span>
        <input type="range" min="0" max="200" step="10" bind:value={taste.strength} oninput={saveTaste} />
      </label>
      <label class="switch">
        <input type="checkbox" bind:checked={taste.skips} onchange={saveTaste} disabled={taste.strength === 0} />
        {t('sp.taste_skips')}
      </label>
      <label class="slider" data-advanced>
        <span class="row-label">
          {t('sp.taste_radio')} <span class="muted">{taste.radio === 0 ? t('out.off') : `${taste.radio}%`}</span>
        </span>
        <input type="range" min="0" max="100" step="5" bind:value={taste.radio} oninput={saveTaste} disabled={taste.strength === 0} />
      </label>
      <label class="pick" data-advanced>
        {t('sp.taste_fade')}
        <select bind:value={taste.fade_days} onchange={saveTaste} disabled={taste.strength === 0}>
          {#each [90, 180, 365] as days (days)}
            <option value={days}>{t('sp.taste_fade_months', { n: Math.round(days / 30.4) })}</option>
          {/each}
          {#if ![0, 90, 180, 365].includes(taste.fade_days)}
            <option value={taste.fade_days}>{t('sp.taste_fade_days', { n: taste.fade_days })}</option>
          {/if}
          <option value={0}>{t('sp.taste_fade_never')}</option>
        </select>
      </label>
      <label class="pick" data-advanced>
        {t('sp.taste_most')}
        <select bind:value={taste.most} onchange={saveTaste} disabled={taste.strength === 0}>
          {#each [...new Set([4, 8, 16, taste.most])].sort((a, b) => a - b) as n (n)}
            <option value={n}>{t('sp.taste_times', { n })}</option>
          {/each}
        </select>
      </label>
      <label class="pick" data-advanced>
        {t('sp.taste_least')}
        <select bind:value={taste.least} onchange={saveTaste} disabled={taste.strength === 0}>
          {#each [...new Set([10, 20, 50, taste.least])].sort((a, b) => a - b) as n (n)}
            <option value={n}>{t('sp.taste_one_in', { n })}</option>
          {/each}
        </select>
      </label>
    </section>
  {/if}
{/if}

<style>
  .slider {
    gap: 2px;
  }

  .row-label {
    display: flex;
    flex-direction: row;
    justify-content: space-between;
    font-size: 0.875rem;
  }

  .pick {
    display: grid;
    gap: 4px;
    font-size: 0.875rem;
  }

  .switch:has(input:disabled),
  .slider:has(input:disabled) {
    opacity: 0.5;
  }
</style>
