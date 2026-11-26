<script>
  import DeviceDisplay from "$lib/components/DeviceDisplay.svelte";
  let devices = [
    { id: 1, name: "Device 1", status: "active" },
    { id: 2, name: "Device 2", status: "inactive" },
    { id: 3, name: "Device 3", status: "active" }
  ];
</script>

<main>
<div class="grid grid-cols-2 gap-0">
{#each devices as device}
  <DeviceDisplay title={device.name} />
{/each}
</div>
</main>

<style>


</style>
