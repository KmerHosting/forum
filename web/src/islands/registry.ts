// Interactive components the browser mounts, by the name the server gives to `page::island`.
// Each one is its own chunk, loaded only on the pages that use it. One file per area, so that
// each area is changed on its own.
import type { Component } from 'solid-js'
import { shellIslands } from '@/islands/shell'
import { contentIslands } from '@/islands/content'
import { memberIslands } from '@/islands/member'
import { staffIslands } from '@/islands/staff'

export type Loader = () => Promise<Component<any>>

export const islands: Record<string, Loader> = { ...shellIslands, ...contentIslands, ...memberIslands, ...staffIslands }
