<script lang="ts">
	let { children } = $props();
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import "../app.css"; // import tailwind
	import '$lib/stores/theme';
	import { refreshAvailablePorts } from '$lib/utils/ports';

	const isActive = (path: string) => {
		const currentPath = page.url.pathname;
		return path === '/'
			? currentPath === path
			: currentPath === path || currentPath.startsWith(`${path}/`);
	};

	onMount(() => {
		void refreshAvailablePorts();
	});
</script>

<nav>
	<a href="/" class:active={isActive('/')} aria-current={isActive('/') ? 'page' : undefined}>Display</a>
	<a href="/config" class:active={isActive('/config')} aria-current={isActive('/config') ? 'page' : undefined}>Config</a>
	<a href="/settings" class:active={isActive('/settings')} aria-current={isActive('/settings') ? 'page' : undefined}>Settings</a>
	<a href="/simulation" class:active={isActive('/simulation')} aria-current={isActive('/simulation') ? 'page' : undefined}>Simulation</a>
	<a href="/test" class:active={isActive('/test')} aria-current={isActive('/test') ? 'page' : undefined}>Test</a>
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
		display: inline-block;
		color: var(--link);
		text-decoration: none;
		font-weight: 500;
		padding: 0.35rem 0.6rem;
		border: 1px solid transparent;
		border-radius: 4px;
	}
	a:hover {
		text-decoration: underline;
	}
	a.active {
		background-color: var(--btn-bg);
		border-color: var(--btn-border);
		box-shadow: inset 0 -2px 0 var(--link);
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