import Editor from './Editor.svelte'
import { mount } from 'svelte'
import './screen.css'
import App from './App.svelte'

mount(location.pathname === '/admin/theme' ? Editor : App, {
  target: document.querySelector('main'),
})
