<script>
  let { label, min, max, step = 1, value = $bindable(), unit = '' } = $props()
</script>

<label>
  {label}<span>{value}{unit}</span>
  <input type="range" {min} {max} {step} bind:value />
</label>

<style>
  label {
    display: block;
    font-weight: 600;
  }
  span {
    float: right;
    color: var(--accent);
    font-variant-numeric: tabular-nums;
  }
  input {
    display: block;
    padding: 0;
    margin: 9px 0 0;
    height: 16px;
    accent-color: var(--accent);
    cursor: pointer;
  }
</style>
