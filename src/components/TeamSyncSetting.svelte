<script lang="ts">
  // Baris pengaturan "Sinkron Team" (Pengaturan → Sinkronisasi cloud, dan halaman Team).
  import { setTeamSyncMinutes, teamApplyPending, teamSync } from '../lib/teamSync';
  import { CHECK_MINUTES, CHOICES, label } from '../lib/teamSyncPlan';

  function pick(e: Event) {
    const minutes = Number((e.currentTarget as HTMLSelectElement).value);
    setTeamSyncMinutes(minutes);
    // Beralih ke otomatis: yang sedang menunggu langsung diterapkan
    if (minutes > 0 && $teamSync.pending.length) void teamApplyPending().catch(() => {});
  }
</script>

<div class="setting-row">
  <div>
    <strong>Sinkron Team</strong>
    <p>
      Mati: GoShell hanya mengecek (saat vault dibuka lalu tiap {CHECK_MINUTES} menit) dan bertanya sebelum mengubah data
      team. Otomatis: pembaruan masuk diam-diam, hanya ada tanda di menu Team. Perubahan Anda sendiri selalu langsung
      dikirim. Berlaku di perangkat ini untuk semua team.
    </p>
  </div>
  <select aria-label="Sinkron Team" value={$teamSync.minutes} onchange={pick}>
    {#each CHOICES as m}<option value={m}>{label(m)}</option>{/each}
  </select>
</div>
