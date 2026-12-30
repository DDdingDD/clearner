/**
 * 页面内事件总线：与 Tauri 的 `listen` / `emit` 同形，喂给真实的 `createEventListeners(listen)`。
 * `Root` 通过 `useTauriEvent` 订阅，所以这里也要像 Tauri 一样异步返回 unlisten。
 */

import type { Event, EventCallback, UnlistenFn } from "@tauri-apps/api/event";

import type { Listen } from "../../src/gateways/events";

type Handler = (event: Event<unknown>) => void;

export class EventBus {
  private readonly handlers = new Map<string, Set<Handler>>();
  private nextId = 1;

  readonly listen: Listen = <T>(name: string, handler: EventCallback<T>) => {
    const set = this.handlers.get(name) ?? new Set<Handler>();
    set.add(handler as unknown as Handler);
    this.handlers.set(name, set);
    return Promise.resolve<UnlistenFn>(() => {
      set.delete(handler as unknown as Handler);
    });
  };

  emit<T>(name: string, payload: T): void {
    const event: Event<T> = { event: name, id: this.nextId++, payload };
    for (const handler of this.handlers.get(name) ?? []) {
      handler(event as Event<unknown>);
    }
  }
}
