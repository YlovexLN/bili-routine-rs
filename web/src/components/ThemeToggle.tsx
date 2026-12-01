/**
 * 主题切换。
 *
 * 两种形态：
 * * `variant="icon"`（默认）：一个循环按钮，点击在 亮/暗 之间切换，用于 Header。
 * * `variant="menu"`：下拉三选一（亮色 / 暗色 / 跟随系统），用于「系统菜单」这类需要
 *   显式表达「跟随系统」的地方。
 *
 * 两者都走 `useTheme()`，与 `web/index.html` 的首屏内联脚本共用 `bilitask-theme`。
 */

import { Monitor, Moon, Sun } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';

import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { useTheme, type ThemeMode } from '@/hooks/useTheme';
import { cn } from '@/lib/utils';

const MODES: ReadonlyArray<{ value: ThemeMode; label: string; icon: LucideIcon }> = [
  { value: 'light', label: '亮色', icon: Sun },
  { value: 'dark', label: '暗色', icon: Moon },
  { value: 'system', label: '跟随系统', icon: Monitor },
];

export interface ThemeToggleProps {
  /** `icon` 单按钮循环切换；`menu` 下拉选择。 */
  variant?: 'icon' | 'menu';
  /** 附加 class（作用于触发按钮）。 */
  className?: string;
}

function ThemeToggleButton({ className }: { className?: string }) {
  const { resolved, toggle } = useTheme();
  const isDark = resolved === 'dark';
  const label = isDark ? '切换到亮色模式' : '切换到暗色模式';
  const Icon = isDark ? Sun : Moon;

  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          type="button"
          variant="ghost"
          size="icon"
          onClick={toggle}
          aria-label={label}
          title={label}
          className={cn('text-muted-foreground hover:text-foreground', className)}
        >
          <Icon className="size-4" />
        </Button>
      </TooltipTrigger>
      <TooltipContent side="bottom">{label}</TooltipContent>
    </Tooltip>
  );
}

function ThemeToggleMenu({ className }: { className?: string }) {
  const { mode, resolved, setMode } = useTheme();
  const ActiveIcon = resolved === 'dark' ? Moon : Sun;

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          type="button"
          variant="ghost"
          size="icon"
          aria-label="选择主题"
          title="选择主题"
          className={cn('text-muted-foreground hover:text-foreground', className)}
        >
          <ActiveIcon className="size-4" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="min-w-[9.5rem]">
        <DropdownMenuLabel>主题</DropdownMenuLabel>
        {MODES.map((item) => {
          const Icon = item.icon;
          const active = mode === item.value;
          return (
            <DropdownMenuItem
              key={item.value}
              onSelect={() => setMode(item.value)}
              className={cn(
                'gap-2',
                active && 'bg-brand-muted text-brand focus:bg-brand-muted focus:text-brand',
              )}
            >
              <Icon className="size-4" />
              <span className="flex-1">{item.label}</span>
              {active ? <span className="size-1.5 rounded-full bg-brand" aria-hidden /> : null}
            </DropdownMenuItem>
          );
        })}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

export function ThemeToggle({ variant = 'icon', className }: ThemeToggleProps) {
  if (variant === 'menu') return <ThemeToggleMenu className={className} />;
  return <ThemeToggleButton className={className} />;
}
