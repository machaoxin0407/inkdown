<script lang="ts">
  import { Ellipsis } from 'lucide-svelte';
  export let label: string;
  export let align: 'left' | 'right' = 'right';
  let host: HTMLDetailsElement;
  let panel: HTMLDivElement;
  function position() {
    if (!host.open) return;
    const box = host.getBoundingClientRect();
    const height = panel.offsetHeight;
    const left = align === 'left' ? box.left : box.right - panel.offsetWidth;
    panel.style.left = Math.max(8, Math.min(left, innerWidth - panel.offsetWidth - 8)) + 'px';
    panel.style.top =
      Math.max(6, box.bottom + height < innerHeight - 8 ? box.bottom + 3 : box.top - height - 3) +
      'px';
  }
  function listen(node: HTMLDetailsElement) {
    const close = () => {
      node.open = false;
    };
    const outside = (event: Event) => {
      if (!host.contains(event.target as Node)) close();
    };
    const scroll = (event: Event) => {
      if (!panel.contains(event.target as Node)) close();
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.stopPropagation();
        close();
        host.querySelector('summary')?.focus();
      }
    };
    const toggle = () => {
      if (host.open) {
        document.querySelectorAll<HTMLDetailsElement>('.directory-menu[open]').forEach((el) => {
          if (el !== host) el.open = false;
        });
        position();
        document.addEventListener('pointerdown', outside);
        document.addEventListener('focusin', outside);
        document.addEventListener('keydown', escape, true);
        document.addEventListener('scroll', scroll, true);
        window.addEventListener('resize', close);
      } else cleanup();
    };
    function cleanup() {
      document.removeEventListener('pointerdown', outside);
      document.removeEventListener('focusin', outside);
      document.removeEventListener('keydown', escape, true);
      document.removeEventListener('scroll', scroll, true);
      window.removeEventListener('resize', close);
    }
    const click = (event: MouseEvent) => {
      if ((event.target as Element).closest('button')) close();
    };
    // The native toggle event is queued. Install dismissal handlers before the next input.
    const observer = new MutationObserver(toggle);
    observer.observe(node, { attributes: true, attributeFilter: ['open'] });
    node.addEventListener('click', click);
    return {
      destroy() {
        cleanup();
        observer.disconnect();
        node.removeEventListener('click', click);
      },
    };
  }
</script>

<details class="directory-menu" bind:this={host} use:listen>
  <summary aria-label={label} title={label}>
    <slot name="trigger"><Ellipsis size={16} /></slot>
  </summary>
  <div class="directory-actions" bind:this={panel}><slot /></div>
</details>
