import { mount } from 'svelte';
import App from './App.svelte';
import './app.css';
import { applyTheme } from './lib/theme';

// Before the first paint, so a picked look does not flash the other one.
applyTheme();

mount(App, { target: document.getElementById('app')! });
