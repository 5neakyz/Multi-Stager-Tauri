<script lang="ts">
	let { children } = $props();
	import { onMount } from 'svelte';
	import "../app.css"; // import tailwind
	import '$lib/stores/theme';
	import { refreshAvailablePorts } from '$lib/utils/ports';

	onMount(() => {
		void refreshAvailablePorts();
	});
</script>

<nav>
	<a href="/">Display</a>
	<a href="/config">Config</a>
	<a href="/settings">Settings</a>
	<a href="/simulation">Simulation</a>
	<a href="/test">Test</a>
	<a href="/circle">circle</a>
	<a href="/MarathonGrid">MarathonGrid</a>
	<a href="/five">five</a>
	<a href="/big%20five">big five</a>
	<a href="/curvefive">curve five</a>
	<a href="/digitalface">digital face</a>
</nav>
<footer>
	<p>Multi-Stager Tauri App</p>
</footer>

<style lang="postcss">
	@reference "tailwindcss";
	nav {
		display: flex;
		gap: 1rem;
		padding: 1rem;
		background-color: var(--nav-bg);
		font-family: "Courier New", Courier, monospace;
		border-bottom: 1px solid var(--border);
	}
	a {
		color: var(--link);
		text-decoration: none;
		font-weight: 500;
	}
	a:hover {
		text-decoration: underline;
	}

	footer {
		position: fixed;
		bottom: 0;
		width: 100%;
		padding: 1rem;
		background-color: var(--nav-bg);
		text-align: center;
		font-family: "Courier New", Courier, monospace;
		color: var(--link);
		border-top: 1px solid var(--border);
	}
</style>
{@render children()}