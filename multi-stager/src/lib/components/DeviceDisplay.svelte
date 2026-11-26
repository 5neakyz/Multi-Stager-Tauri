<script>
  export let title = "Device Display";
  let exampleText = [
    '\x1b[2J\r\t\t\tMain Menu\r\r\n',
    '\r\n',
    '\n',
    '\t\t  1 - Debugs\r\n',
    '\t\t  2 - Logs\r\n',
    '\t\t  3 - View Config\r\n',
    '\t\t  4 - Status Screen\r\n',
    '\t\t  5 - Configure\r\n',
    '\t\t  6 - Download\r\n',
    '\t\t  7 - Telematic Event Data\r\n',
    '\t\t  8 - Telematic Summary Data\r\n',
    '\t\t  9 - Advanced Menu\r\n',
    '\t\t  b - Performance Counters Screen\r\n',
    '\t\t  c - Commissioning Menu\r\n',
    '\t\t  f - Production Test Screen\r\n',
    '\t\t  g - System Info Screen\r\n',
    '\r\n', '\r\n',
    ' Enter option >\x1b[2J\x1b[2J\r\t\t\tView Config\r\r\n',
    '\r\n', '\n',
    'sz 0x270\r\n',
];
</script>

<style>
  .frame {
    min-height: 600px;
    border: 1px solid var(--border);
    border-radius: 1rem;
    padding: 0.5rem;
    margin: 0.5rem;
    font-family: "Courier New", Courier, monospace;
  }

  .header {
    font-size: 1.05rem;
    font-weight: 600;
    margin-bottom: 0.75rem;
  }
</style>

<div class="frame">
  <div class="header">{title}</div>
  <div class="device-display">
  {#each exampleText as line}
    <p>{line}</p>
  {/each }
  </div>
</div>
