import { useEffect, useState } from 'react';

const MOBILE_QUERY = '(max-width: 767px)';
const TABLET_QUERY = '(max-width: 1023px)';
const PORTRAIT_QUERY = '(orientation: portrait)';

function getViewportMode() {
  if (typeof window === 'undefined' || !window.matchMedia) {
    return 'desktop';
  }
  if (window.matchMedia(MOBILE_QUERY).matches) return 'mobile';
  if (window.matchMedia(TABLET_QUERY).matches) return 'tablet';
  return 'desktop';
}

function getIsPortrait() {
  if (typeof window === 'undefined' || !window.matchMedia) {
    return false;
  }
  return window.matchMedia(PORTRAIT_QUERY).matches;
}

export default function useViewportMode() {
  const [mode, setMode] = useState(getViewportMode);
  const [isPortrait, setIsPortrait] = useState(getIsPortrait);

  useEffect(() => {
    if (typeof window === 'undefined' || !window.matchMedia) return undefined;

    const mobileMql = window.matchMedia(MOBILE_QUERY);
    const tabletMql = window.matchMedia(TABLET_QUERY);
    const portraitMql = window.matchMedia(PORTRAIT_QUERY);

    const update = () => {
      setMode(getViewportMode());
      setIsPortrait(portraitMql.matches);
    };

    update();
    mobileMql.addEventListener('change', update);
    tabletMql.addEventListener('change', update);
    portraitMql.addEventListener('change', update);

    return () => {
      mobileMql.removeEventListener('change', update);
      tabletMql.removeEventListener('change', update);
      portraitMql.removeEventListener('change', update);
    };
  }, []);

  return { mode, isPortrait };
}
