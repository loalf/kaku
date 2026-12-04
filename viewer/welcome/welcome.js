// The welcome window's button: the app's Open dialog.
document.getElementById('open').addEventListener('click', () => {
  window.__TAURI__.core.invoke('open_dialog');
});
