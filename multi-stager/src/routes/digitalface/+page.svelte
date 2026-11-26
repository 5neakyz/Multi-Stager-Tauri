<script lang="ts">
  const litGreen = "#a4cb16";
  const unlitGreen = "#1e1f24";
  let segments = $state({
    top: true,
    upperLeft: true,
    upperRight: true,
    middle: true,
    lowerLeft: true,
    lowerRight: true,
    bottom: true
  });

  const horizontalGlyphs = ["  55555555555 ", "555555555555555", "555555555555555", "  55555555555 "];
  const verticalGlyphs = [" 555 ", "55555", "55555","55555","55555", "55555", "55555", "55555", " 555 "];

</script>

<main class="main">
  <div class="display" role="group" aria-label="Seven-segment digital clock display">
    <button
      type="button"
      class="segment horizontal top"
      style:background={segments.top ? litGreen : unlitGreen}
      aria-label="Top segment"
      aria-pressed={segments.top}
      onclick={() => (segments.top = !segments.top)}
    ></button>
    <button
      type="button"
      class="segment vertical upper-left"
      style:background={segments.upperLeft ? litGreen : unlitGreen}
      aria-label="Upper-left segment"
      aria-pressed={segments.upperLeft}
      onclick={() => (segments.upperLeft = !segments.upperLeft)}
    ></button>
    <button
      type="button"
      class="segment vertical upper-right"
      style:background={segments.upperRight ? litGreen : unlitGreen}
      aria-label="Upper-right segment"
      aria-pressed={segments.upperRight}
      onclick={() => (segments.upperRight = !segments.upperRight)}
    ></button>
    <button
      type="button"
      class="segment horizontal middle"
      style:background={segments.middle ? litGreen : unlitGreen}
      aria-label="Middle segment"
      aria-pressed={segments.middle}
      onclick={() => (segments.middle = !segments.middle)}
    ></button>
    <button
      type="button"
      class="segment vertical lower-left"
      style:background={segments.lowerLeft ? litGreen : unlitGreen}
      aria-label="Lower-left segment"
      aria-pressed={segments.lowerLeft}
      onclick={() => (segments.lowerLeft = !segments.lowerLeft)}
    ></button>
    <button
      type="button"
      class="segment vertical lower-right"
      style:background={segments.lowerRight ? litGreen : unlitGreen}
      aria-label="Lower-right segment"
      aria-pressed={segments.lowerRight}
      onclick={() => (segments.lowerRight = !segments.lowerRight)}
    ></button>
    <button
      type="button"
      class="segment horizontal bottom"
      style:background={segments.bottom ? litGreen : unlitGreen}
      aria-label="Bottom segment"
      aria-pressed={segments.bottom}
      onclick={() => (segments.bottom = !segments.bottom)}
    ></button>
  </div>
  <div class="glyph-arrays">
    <div class="glyph-array" aria-label="Horizontal segment text">
      {#each horizontalGlyphs as line}
        <span>{line}</span>
      {/each}
    </div>
    <div class="glyph-array" aria-label="Vertical segment text">
      {#each verticalGlyphs as line}
        <span>{line}</span>
      {/each}
    </div>
  </div>
</main>

<style>
  .main {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    min-height: 100vh;
    padding: 1rem;
    box-sizing: border-box;
    background-color: #131316;
  }

  .glyph-arrays {
    display: flex;
    gap: 2rem;
    color: #a4cb16;
    white-space: pre;
  }

  .glyph-array {
    display: flex;
    flex-direction: column;
    line-height: 1;
  }

  .display {
    position: relative;
    width: min(42vw, 15rem);
    height: min(70vh, 26rem);
    min-width: 9rem;
    min-height: 15rem;
  }

  .segment {
    position: absolute;
    padding: 0;
    border: 0;
    cursor: pointer;
    transition: background-color 150ms ease, filter 150ms ease;
  }

  .segment[aria-pressed="true"] {
    filter: drop-shadow(0 0 0.5rem rgb(164 203 22 / 45%));
  }

  .segment:focus-visible {
    outline: 2px solid #fff;
    outline-offset: 3px;
  }

  .horizontal {
    left: 14%;
    width: 72%;
    height: 8%;
    clip-path: polygon(8% 0, 92% 0, 100% 50%, 92% 100%, 8% 100%, 0 50%);
  }

  .vertical {
    width: 12%;
    height: 38%;
    clip-path: polygon(50% 0, 100% 8%, 100% 92%, 50% 100%, 0 92%, 0 8%);
  }

  .top {
    top: 0;
  }

  .upper-left {
    top: 6%;
    left: 0;
  }

  .upper-right {
    top: 6%;
    right: 0;
  }

  .middle {
    top: 46%;
  }

  .lower-left {
    bottom: 6%;
    left: 0;
  }

  .lower-right {
    right: 0;
    bottom: 6%;
  }

  .bottom {
    bottom: 0;
  }
</style>
