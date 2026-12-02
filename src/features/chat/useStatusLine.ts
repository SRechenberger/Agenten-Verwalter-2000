import { useEffect, useMemo, useRef, useState } from 'react';
import { useNow } from '@/features/background/useNow';
import {
  countLabel,
  isThinkingText,
  nextSwitchAt,
  readToolActivity,
  thinkingSeconds,
  wantedText,
} from '@/features/chat/statusLine';
import type { ToolActivity } from '@/features/chat/statusLine';
import type { ChatEntry } from '@/lib/bindings/ChatEntry';

interface StatusLineInput {
  entries: readonly ChatEntry[];
  isWorking: boolean;
  /** Seit wann der Agent denkt (ms seit Epoche); `null` ohne Denken. */
  thinkingSince: number | null;
}

export interface StatusLine {
  /** Der gezeigte Text zum Werkzeug oder Denken; `null`, solange keiner feststeht. */
  text: string | null;
  /** „· 3 Aufrufe“ bzw. beim Denken „· 12 s“; `null` ohne. */
  count: string | null;
}

/** Der Text der Arbeitszeile, ruhig getaktet: erster Wechsel frühestens 1 s nach Arbeitsbeginn, danach höchstens alle 4 s.
 *  Die Sekunden beim Denken zählen jede Sekunde weiter, ohne den Text zu wechseln. */
export function useStatusLine({ entries, isWorking, thinkingSince }: StatusLineInput): StatusLine {
  const [shown, setShown] = useState<string | null>(null);
  const clockRef = useRef<{ workStart: number | null; lastChange: number | null }>({
    workStart: null,
    lastChange: null,
  });
  const { running, calls }: ToolActivity = useMemo(() => readToolActivity(entries), [entries]);
  const wanted: string | null = useMemo(
    () => wantedText(running, thinkingSince),
    [running, thinkingSince],
  );

  useEffect(() => {
    if (!isWorking) {
      return undefined;
    }
    clockRef.current = { workStart: Date.now(), lastChange: null };
    return (): void => {
      clockRef.current = { workStart: null, lastChange: null };
      setShown(null);
    };
  }, [isWorking]);

  useEffect(() => {
    const workStart: number | null = clockRef.current.workStart;
    if (!isWorking || workStart === null || wanted === null || shown === wanted) {
      return undefined;
    }
    const timer: number = window.setTimeout(
      (): void => {
        clockRef.current.lastChange = Date.now();
        setShown(wanted);
      },
      Math.max(0, nextSwitchAt(workStart, clockRef.current.lastChange) - Date.now()),
    );
    return (): void => {
      window.clearTimeout(timer);
    };
  }, [isWorking, wanted, shown]);

  const isThinkingShown: boolean = isWorking && isThinkingText(shown) && thinkingSince !== null;
  const now: number = useNow(isThinkingShown);
  const seconds: number | null =
    isThinkingShown && thinkingSince !== null ? thinkingSeconds(thinkingSince, now) : null;

  return { text: isWorking ? shown : null, count: isWorking ? countLabel(calls, seconds) : null };
}
