import { describe, expect, it } from 'vitest';

import { createSseParser } from './sse';

describe('createSseParser', () => {
  it('разбирает событие, пришедшее целиком', () => {
    const events: string[] = [];
    const push = createSseParser((payload) => events.push(payload));

    push('data: [{"a":1}]\n\n');
    expect(events).toEqual(['[{"a":1}]']);
  });

  it('склеивает событие, разрезанное между чанками', () => {
    const events: string[] = [];
    const push = createSseParser((payload) => events.push(payload));

    push('data: [{"pr');
    push('inter":1}]\n');
    push('\n');
    expect(events).toEqual(['[{"printer":1}]']);
  });

  it('игнорирует keep-alive комментарии и пустые события', () => {
    const events: string[] = [];
    const push = createSseParser((payload) => events.push(payload));

    push(': keep-alive\n\n');
    push('\n\n');
    push('event: message\ndata: []\n\n');
    expect(events).toEqual(['[]']);
  });

  it('склеивает несколько строк data одного события', () => {
    const events: string[] = [];
    const push = createSseParser((payload) => events.push(payload));

    push('data: line-one\ndata: line-two\n\n');
    expect(events).toEqual(['line-one\nline-two']);
  });

  it('понимает переводы строк CRLF', () => {
    const events: string[] = [];
    const push = createSseParser((payload) => events.push(payload));

    push('data: []\r\n\r\n');
    expect(events).toEqual(['[]']);
  });
});
