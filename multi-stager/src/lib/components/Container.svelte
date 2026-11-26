<script lang="ts">
	export let padding: string = '1rem';
    export let margin: string = '1rem';
	export let borderColor: string = 'var(--border, #e5e7eb)';
	export let radius: string = '8px';
	export let shadow: string = 'none';
	export let className: string = '';
	export let style: string = '';
</script>

<div
	class={className}
	style={`padding: ${padding}; margin: ${margin}; border: 1px solid ${borderColor}; border-radius: ${radius}; box-shadow: ${shadow}; ${style}`}
>
	<slot />
</div>

<style>

</style>
