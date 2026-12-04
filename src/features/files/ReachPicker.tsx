import { useEffect, useRef, useState } from 'react';
import type { ChangeEvent, KeyboardEvent, ReactElement } from 'react';
import { sameChoice } from '@/features/files/filesReach';
import type { ReachChoice, ReachGroup, ReachOption } from '@/features/files/filesReach';
import './ReachPicker.css';

interface ReachPickerProps {
  /** Einträge in Reihenfolge der Gruppen: Vorhaben, Umsetzungen, Sessions. */
  options: readonly ReachOption[];
  selected: ReachChoice;
  onSelect: (choice: ReachChoice) => void;
  onClose: () => void;
}

/** Aufklapper der Reichweite mit Suchfeld; Pfeiltasten wählen, Enter übernimmt, Esc schließt. Der Eintrag, der an
 *  diesem Ort ohne Wahl gilt, trägt „Standard hier“. */
export function ReachPicker({
  options,
  selected,
  onSelect,
  onClose,
}: ReachPickerProps): ReactElement {
  const [query, setQuery] = useState<string>('');
  const [activeIndex, setActiveIndex] = useState<number>(0);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    function handlePointerDown(event: PointerEvent): void {
      const target: EventTarget | null = event.target;
      if (target instanceof Node && rootRef.current?.contains(target) !== true) {
        onClose();
      }
    }
    // Erst nach dem Klick, der den Aufklapper geöffnet hat.
    const timer: number = window.setTimeout(() => {
      document.addEventListener('pointerdown', handlePointerDown);
    }, 0);
    return (): void => {
      window.clearTimeout(timer);
      document.removeEventListener('pointerdown', handlePointerDown);
    };
  }, [onClose]);

  const needle: string = query.trim().toLowerCase();
  const shown: ReachOption[] = options.filter(
    (option: ReachOption) => needle === '' || option.label.toLowerCase().includes(needle),
  );
  const active: number = Math.min(activeIndex, shown.length - 1);

  function handleKeyDown(event: KeyboardEvent<HTMLInputElement>): void {
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      setActiveIndex(Math.min(shown.length - 1, active + 1));
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      setActiveIndex(Math.max(0, active - 1));
    } else if (event.key === 'Enter') {
      event.preventDefault();
      const option: ReachOption | undefined = shown[active];
      if (option !== undefined) {
        onSelect(option.choice);
      }
    } else if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      onClose();
    }
  }

  function renderOption(option: ReachOption, index: number): ReactElement {
    const isSelected: boolean = sameChoice(option.choice, selected);
    const previous: ReachGroup | undefined = shown[index - 1]?.group;
    return (
      <div key={`${option.choice.kind}:${'id' in option.choice ? option.choice.id : ''}`}>
        {previous !== option.group && (
          <div className="reach-picker__group" role="presentation">
            {option.group}
          </div>
        )}
        <div
          id={`reach-picker-option-${String(index)}`}
          role="option"
          tabIndex={-1}
          aria-selected={isSelected}
          className={`reach-picker__option${isSelected ? ' reach-picker__option--selected' : ''}${
            index === active ? ' reach-picker__option--active' : ''
          }`}
          title={option.label}
          onClick={(): void => {
            onSelect(option.choice);
          }}
          onKeyDown={(event: KeyboardEvent<HTMLDivElement>): void => {
            if (event.key === 'Enter' || event.key === ' ') {
              event.preventDefault();
              onSelect(option.choice);
            }
          }}
          onPointerEnter={(): void => {
            setActiveIndex(index);
          }}
        >
          <span className="reach-picker__label">{option.label}</span>
          {option.isDefault && <span className="reach-picker__default">Standard hier</span>}
        </div>
      </div>
    );
  }

  return (
    <div ref={rootRef} className="reach-picker">
      <input
        className="reach-picker__search"
        type="text"
        placeholder="Reichweite suchen"
        aria-label="Reichweite suchen"
        aria-controls="reach-picker-list"
        aria-activedescendant={active < 0 ? undefined : `reach-picker-option-${String(active)}`}
        autoComplete="off"
        spellCheck={false}
        // Der Aufklapper öffnet auf Klick und soll sofort tippbar sein.
        autoFocus
        value={query}
        onChange={(event: ChangeEvent<HTMLInputElement>): void => {
          setQuery(event.target.value);
          setActiveIndex(0);
        }}
        onKeyDown={handleKeyDown}
      />
      <div
        id="reach-picker-list"
        className="reach-picker__list"
        role="listbox"
        aria-label="Reichweite"
      >
        {shown.map(renderOption)}
        {shown.length === 0 && <p className="reach-picker__empty">Nichts passt zur Suche.</p>}
      </div>
    </div>
  );
}
