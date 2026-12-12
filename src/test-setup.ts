// Happy DOM 21 no longer provides window.print; tests replace this stub as needed.
if (typeof window !== 'undefined' && !window.print) window.print = () => {}
if (typeof window !== 'undefined' && !window.prompt) window.prompt = () => null
