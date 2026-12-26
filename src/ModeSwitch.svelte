<script lang="ts">
  import { BookOpen, Pencil, Columns2 } from 'lucide-svelte';
  import type { Mode } from './lib/shell';
  export let mode: Mode;
  export let disabled: boolean;
  export let choose: (mode: Mode) => void;
  const modes = [
    { id: 'read', label: '阅读', icon: BookOpen },
    { id: 'edit', label: '编辑', icon: Pencil },
    { id: 'split', label: '分栏', icon: Columns2 },
  ] as const;
</script>

<div class="mode-toggle" role="group" aria-label="显示模式">
  {#each modes as item}
    <button
      class:chosen={mode === item.id}
      aria-pressed={mode === item.id}
      {disabled}
      on:click={() => choose(item.id)}
    >
      <svelte:component this={item.icon} size={16} />{item.label}
    </button>
  {/each}
</div>
