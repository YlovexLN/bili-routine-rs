import { clsx, type ClassValue } from 'clsx';
import { twMerge } from 'tailwind-merge';

/** 合并 className：clsx 处理条件拼接，tailwind-merge 让后写的工具类覆盖前者。 */
export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}
