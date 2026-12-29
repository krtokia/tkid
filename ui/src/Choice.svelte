<script>
  let { label, values, value = $bindable(), locked = '' } = $props()
</script>

<fieldset>
  <legend>{label}</legend>
  <div>
    {#each Object.entries(values) as [key, item]}
      <button
        aria-pressed={String(value) === key}
        disabled={locked === key}
        onclick={() => (value = typeof value === 'number' ? Number(key) : key)}
      >
        <i aria-hidden="true" data-icon={key}>{item[1]}</i>{item[0]}
      </button>
    {/each}
  </div>
</fieldset>

<style>
  fieldset {
    border: none;
    padding: 0;
    margin: 0;
    min-width: 0;
  }
  legend {
    padding: 0;
    margin-bottom: 9px;
    font-weight: 650;
  }
  div {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(61px, 1fr));
    gap: 6px;
  }
  div:has(button:nth-child(6)) {
    grid-template-columns: repeat(3, 1fr);
  }
  button {
    background: white;
    border: 1px solid #dbe2ee;
    text-align: center;
    color: #44516c;
    font-size: 12px;
    font-weight: 550;
    padding: 5px;
    border-radius: 11px;
  }
  button[aria-pressed='true'] {
    color: #1e4dcc;
    background: #f3f7ff;
    border-color: #2b5be5;
    box-shadow: inset 0 0 0 1px #2b5be5;
  }
  button:disabled {
    cursor: default;
  }
  i {
    display: grid;
    place-items: center;
    height: 32px;
    border-radius: 6px;
    margin-bottom: 3px;
    font: 650 19px/1 system-ui;
    background: #eef2fa;
    color: #5b6d94;
  }
  [aria-pressed='true'] i {
    background: #e3ebff;
    color: #254cc7;
  }
  i[data-icon='aurora'] {
    background: linear-gradient(135deg, #152259, #12bfad, #6b4ff7, #ff91dd);
  }
  i[data-icon='particles'] {
    background:
      radial-gradient(ellipse at 20% 0%, #21ddcf, transparent 60%),
      linear-gradient(140deg, #291866, #882eca);
    color: white;
  }
  i[data-icon='waves'] {
    background: radial-gradient(
      ellipse 90% 150% at 70% 180%,
      #6aafc4 72%,
      #38778e 73% 83%,
      #1e3c58 84%
    );
  }
  i[data-icon='drift'],
  i[data-icon='gradient'] {
    background: linear-gradient(120deg, #ffbf99, #df96cf, #8273e3);
  }
  i[data-icon='kenburns'],
  i[data-icon='image'] {
    background:
      linear-gradient(155deg, transparent 55%, #35665d 56%),
      linear-gradient(210deg, #f9ead4 57%, #689388 58%);
    color: #1c3933;
  }
  i[data-icon='solid'] {
    background: #b3c7f5;
  }
  i[data-icon='blur'] {
    filter: blur(1.5px);
  }
  i[data-icon='fade'] {
    color: #94a6ca;
  }
  i[data-icon='400'] {
    font-weight: 400;
  }
  i[data-icon='500'] {
    font-weight: 500;
  }
  i[data-icon='600'] {
    font-weight: 600;
  }
</style>
