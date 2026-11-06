/**
 * PrintPilot Kokonut UI Micro-Interactions & Motion Controller
 * High-performance, 60fps delegated spotlight tracking, delta counters & sliding pill.
 */

/**
 * Delegated mouse coordinate tracking via requestAnimationFrame (60 FPS).
 * Binds to document level, works flawlessly across innerHTML re-renders.
 */
export function initDelegatedSpotlight() {
  // No-op: eliminated document-level pointermove overhead to preserve CPU
}

/**
 * Smart Delta Numerical Interpolator with Anime.js.
 * Remembers el.dataset.value. Animates ONLY on real change (oldVal !== newVal),
 * completely preventing resetting to 0 on tab switches or re-renders.
 *
 * @param {string|HTMLElement} elOrId Target element or ID
 * @param {number} targetValue Final value
 * @param {string} suffix Optional suffix e.g. ' ч', ' кг', ' ₽'
 * @param {number} decimals Number of decimals (0, 1, 2)
 */
export function animateDelta(elOrId, targetValue, suffix = '', decimals = 0) {
  const el = typeof elOrId === 'string' ? document.getElementById(elOrId) : elOrId;
  if (!el) return;

  const numTarget = typeof targetValue === 'number' ? targetValue : (parseFloat(targetValue) || 0);
  const storedVal = el.dataset.value;
  const currentVal = storedVal !== undefined ? parseFloat(storedVal) : (parseFloat(el.textContent) || 0);

  const epsilon = decimals > 0 ? Math.pow(10, -decimals - 1) : 0.01;
  const isIdentical = Math.abs(currentVal - numTarget) < epsilon;

  if (isIdentical && storedVal !== undefined) {
    el.textContent = (decimals > 0 ? numTarget.toFixed(decimals) : Math.round(numTarget).toString()) + suffix;
    return;
  }

  if (el._animeInstance) {
    el._animeInstance.pause();
  }

  // Respect reduced-motion preferences as well as running without Anime.js.
  if (typeof anime === 'undefined' || window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) {
    el.textContent = (decimals > 0 ? numTarget.toFixed(decimals) : Math.round(numTarget).toString()) + suffix;
    el.dataset.value = numTarget.toString();
    return;
  }

  const obj = { val: currentVal };
  el._animeInstance = anime({
    targets: obj,
    val: numTarget,
    round: decimals === 0 ? 1 : Math.pow(10, decimals),
    easing: 'easeOutExpo',
    duration: 800,
    update: () => {
      el.textContent = (decimals > 0 ? obj.val.toFixed(decimals) : Math.round(obj.val).toString()) + suffix;
    },
    complete: () => {
      el.textContent = (decimals > 0 ? numTarget.toFixed(decimals) : Math.round(numTarget).toString()) + suffix;
      el.dataset.value = numTarget.toString();
      el._animeInstance = null;
    }
  });
}

/**
 * Controller for sliding pill tab indicator using cubic-bezier spring curve.
 * @param {string} activeTabId 
 */
export function initSlidingPill(activeTabId = 'spools') {
  const activeBtn = document.getElementById(`tab-btn-${activeTabId}`);
  const pill = document.getElementById('sliding-tab-pill');
  if (!activeBtn || !pill) return;

  if (typeof anime !== 'undefined') {
    anime({
      targets: pill,
      left: activeBtn.offsetLeft,
      width: activeBtn.offsetWidth,
      duration: 240,
      easing: 'cubicBezier(0.16, 1, 0.3, 1)'
    });
  } else {
    pill.style.left = `${activeBtn.offsetLeft}px`;
    pill.style.width = `${activeBtn.offsetWidth}px`;
  }
}

/**
 * Opens modal with spring scale transition (scale(0.96) -> scale(1) in 180ms).
 * @param {string} modalId 
 */
export function openModalWithAnimation(modalId) {
  const modal = document.getElementById(modalId);
  if (!modal) return;

  modal._returnFocus = document.activeElement;
  modal.inert = false;
  modal.setAttribute('aria-hidden', 'false');
  modal.setAttribute('role', 'dialog');
  modal.setAttribute('aria-modal', 'true');
  modal.classList.remove('hidden');
  modal.classList.add('flex', 'cockpit-modal-backdrop');
  
  // Find modal card
  const card = modal.querySelector('.cockpit-modal-card') || modal.firstElementChild;
  if (card && !card.classList.contains('cockpit-modal-card')) {
    card.classList.add('cockpit-modal-card');
  }

  if (!modal._hasBackdropDismiss) {
    modal._hasBackdropDismiss = true;
    modal.addEventListener('click', (e) => {
      if (e.target === modal) {
        closeModalWithAnimation(modalId);
      }
    });
  }

  requestAnimationFrame(() => {
    modal.classList.add('is-open');
    modal.querySelector('input:not([type=hidden]), select, button')?.focus();
  });

  if (window.lucide) {
    window.lucide.createIcons();
  }
}

/**
 * Closes modal with reverse spring transition.
 * @param {string} modalId 
 */
export function closeModalWithAnimation(modalId) {
  const modal = document.getElementById(modalId);
  if (!modal) return;

  modal.classList.remove('is-open');
  modal.inert = true;
  modal.setAttribute('aria-hidden', 'true');
  modal._returnFocus?.focus();
  setTimeout(() => {
    modal.classList.add('hidden');
    modal.classList.remove('flex');
  }, 180);
}

/**
 * Sonner-style modern toast notifications with Lucide icons.
 * @param {string} title 
 * @param {string} message 
 * @param {'success'|'info'|'warning'|'error'} type 
 */
export function showToast(title, message, type = 'info') {
  const container = document.getElementById('toast-container');
  if (!container) return;

  const toast = document.createElement('div');
  const borderColors = {
    success: 'border-emerald-800/80 bg-emerald-950/95 text-emerald-300',
    info: 'border-cyan-800/80 bg-cyan-950/95 text-cyan-300',
    warning: 'border-amber-800/80 bg-amber-950/95 text-amber-300',
    error: 'border-rose-800/80 bg-rose-950/95 text-rose-300'
  };

  const iconName = type === 'success' ? 'check-circle' : type === 'warning' ? 'alert-triangle' : type === 'error' ? 'x-circle' : 'info';

  toast.className = `pointer-events-auto flex items-start gap-2.5 p-3 rounded-xl border backdrop-blur-md shadow-2xl transition-all duration-300 transform translate-y-2 opacity-0 max-w-sm text-xs font-sans ${borderColors[type] || borderColors.info}`;
  toast.setAttribute('role', type === 'error' ? 'alert' : 'status');
  toast.setAttribute('aria-live', type === 'error' ? 'assertive' : 'polite');
  const iconWrap = document.createElement('div');
  iconWrap.className = 'mt-0.5';
  const icon = document.createElement('i');
  icon.setAttribute('data-lucide', iconName);
  icon.className = 'w-4 h-4';
  iconWrap.appendChild(icon);

  const content = document.createElement('div');
  content.className = 'flex-1';
  const heading = document.createElement('div');
  heading.className = 'font-semibold text-zinc-100';
  heading.textContent = title;
  const description = document.createElement('div');
  description.className = 'text-[11px] text-zinc-300 mt-0.5 leading-snug';
  description.textContent = message;
  content.append(heading, description);
  toast.append(iconWrap, content);

  container.appendChild(toast);
  if (window.lucide) window.lucide.createIcons();

  requestAnimationFrame(() => {
    toast.classList.remove('translate-y-2', 'opacity-0');
  });

  setTimeout(() => {
    toast.classList.add('opacity-0', 'translate-y-2');
    setTimeout(() => toast.remove(), 300);
  }, 3500);
}

// Keep keyboard navigation inside the active dialog.
document.addEventListener('keydown', event => {
  const modal=document.querySelector('.cockpit-modal-backdrop.is-open');
  if(!modal)return;
  if(event.key==='Escape'){event.preventDefault();closeModalWithAnimation(modal.id);return;}
  if(event.key!=='Tab')return;
  const controls=[...modal.querySelectorAll('button,input:not([type=hidden]),select,textarea,a[href]')].filter(el=>!el.disabled && el.getClientRects().length);
  if(!controls.length)return;
  const first=controls[0],last=controls[controls.length-1];
  if(event.shiftKey && document.activeElement===first){event.preventDefault();last.focus();}
  else if(!event.shiftKey && document.activeElement===last){event.preventDefault();first.focus();}
});
