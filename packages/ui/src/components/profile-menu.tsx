"use client";

import type { ReactNode } from "react";
import { Menu } from "@base-ui/react/menu";
import { ChevronsUpDown, LogOut, Monitor, Moon, Sun } from "lucide-react";
import {
  DropdownContent,
  DropdownLabel,
  DropdownMenu,
  DropdownSeparator,
  DropdownTrigger,
  MenuItem,
  type DropdownContentProps,
} from "./dropdown";
import { UserAvatar } from "./user-avatar";
import type { IconComponent } from "../lib/icon-context";
import { useShape } from "../lib/shape-context";
import { cn } from "../lib/utils";

export interface ProfileMenuItem {
  id: string;
  label: string;
  icon?: IconComponent;
  /** Shown at the end of the row. */
  value?: ReactNode;
  onSelect: () => void;
  /** Marks the current page. */
  active?: boolean;
  /** Draws a separator above this item. */
  separated?: boolean;
}

export type ProfileMenuTheme = "light" | "dark" | "system";

export interface ProfileMenuProps {
  name: string;
  /** Second line of the trigger, e.g. role. */
  detail?: ReactNode;
  /** Second line of the menu header, e.g. email. Defaults to `detail`. */
  menuDetail?: ReactNode;
  avatarUrl?: string | null;
  /** Replaces the trigger avatar, e.g. an image resolved over native IPC. Size it `size-7`. */
  avatar?: ReactNode;
  /** Replaces the menu header avatar. Size it `size-9`. */
  menuAvatar?: ReactNode;
  items: ProfileMenuItem[];
  theme?: ProfileMenuTheme;
  /** Adds the theme control. */
  onThemeChange?: (theme: ProfileMenuTheme) => void;
  /** Adds Sign out as the last item. */
  onSignOut?: () => void;
  signingOut?: boolean;
  side?: DropdownContentProps["side"];
  align?: DropdownContentProps["align"];
  /** Avatar-only trigger, for a collapsed sidebar. */
  collapsed?: boolean;
  /** Applied to the trigger. */
  className?: string;
}

const THEMES = [
  { value: "light", label: "Light", icon: Sun },
  { value: "dark", label: "Dark", icon: Moon },
  { value: "system", label: "System", icon: Monitor },
] as const;

/** Account menu with its sidebar trigger row. */
export function ProfileMenu({
  name,
  detail,
  menuDetail = detail,
  avatarUrl,
  avatar,
  menuAvatar,
  items,
  theme,
  onThemeChange,
  onSignOut,
  signingOut,
  side = "top",
  align = "start",
  collapsed = false,
  className,
}: ProfileMenuProps) {
  const shape = useShape();
  const current = items.some((item) => item.active);

  return (
    <DropdownMenu>
      <DropdownTrigger
        type="button"
        aria-label={`Account menu: ${name}`}
        title={collapsed ? name : undefined}
        className={cn(
          "flex shrink-0 cursor-pointer items-center text-left outline-none transition-colors duration-80 hover:bg-hover focus-visible:ring-1 focus-visible:ring-[color:var(--focus-ring)] data-[popup-open]:bg-active",
          collapsed ? "size-10 justify-center" : "min-h-9 w-full min-w-0 gap-2.5 px-2 py-1.5",
          current && "bg-active",
          shape.item,
          className,
        )}
      >
        {avatar ?? <UserAvatar name={name} avatarUrl={avatarUrl ?? undefined} className="size-7 rounded-md" />}
        {!collapsed && (
          <>
            <span className="grid min-w-0 flex-1 leading-tight">
              <span className="truncate text-body font-medium text-foreground">{name}</span>
              {detail ? <span className="truncate text-micro text-muted-foreground">{detail}</span> : null}
            </span>
            <ChevronsUpDown className="size-3.5 shrink-0 text-muted-foreground" aria-hidden />
          </>
        )}
      </DropdownTrigger>
      <DropdownContent side={side} align={align} className="w-60">
        <DropdownLabel className="flex items-center gap-2.5 py-2">
          {menuAvatar ?? <UserAvatar name={name} avatarUrl={avatarUrl ?? undefined} className="size-9 rounded-lg" />}
          <span className="grid min-w-0 flex-1">
            <span className="truncate text-body font-medium text-foreground">{name}</span>
            {menuDetail ? <span className="truncate text-caption font-normal">{menuDetail}</span> : null}
          </span>
        </DropdownLabel>
        {items.length > 0 && <DropdownSeparator />}
        {items.map((item, index) => (
          <ProfileMenuRow key={item.id} item={item} index={index} />
        ))}
        {onThemeChange && (
          <>
            <DropdownSeparator />
            {/* Kept out of the fluid-hover list, which measures rows on one axis only. */}
            <div
              className="shrink-0"
              onMouseMove={(event) => event.stopPropagation()}
              onClick={(event) => event.stopPropagation()}
            >
              <Menu.RadioGroup
                aria-label="Theme"
                value={theme ?? null}
                onValueChange={(value) => onThemeChange(value as ProfileMenuTheme)}
                className="relative z-10 flex gap-0.5"
              >
                {THEMES.map(({ value, label, icon: Icon }) => (
                  <Menu.RadioItem
                    key={value}
                    value={value}
                    label={label}
                    closeOnClick={false}
                    className={cn(
                      "flex h-8 min-w-0 flex-1 cursor-pointer items-center justify-center gap-1.5 text-caption text-muted-foreground outline-none transition-colors duration-80 data-[checked]:bg-active data-[checked]:font-medium data-[checked]:text-foreground data-[highlighted]:bg-hover data-[highlighted]:text-foreground focus-visible:ring-1 focus-visible:ring-[color:var(--focus-ring)]",
                      shape.item,
                    )}
                  >
                    <Icon className="size-3.5 shrink-0" strokeWidth={1.75} aria-hidden />
                    <span className="truncate">{label}</span>
                  </Menu.RadioItem>
                ))}
              </Menu.RadioGroup>
            </div>
          </>
        )}
        {onSignOut && (
          <>
            <DropdownSeparator />
            <MenuItem
              index={items.length}
              icon={LogOut}
              label="Sign out"
              destructive
              disabled={signingOut}
              onSelect={onSignOut}
            />
          </>
        )}
      </DropdownContent>
    </DropdownMenu>
  );
}

function ProfileMenuRow({ item, index }: { item: ProfileMenuItem; index: number }) {
  return (
    <>
      {item.separated && <DropdownSeparator />}
      <MenuItem
        index={index}
        icon={item.icon}
        label={item.label}
        aria-current={item.active ? "page" : undefined}
        onSelect={item.onSelect}
        // MenuItem has no trailing slot: its `leading` one is reordered to the end.
        leading={
          item.value != null ? (
            <span className="text-caption text-muted-foreground tabular-nums">{item.value}</span>
          ) : undefined
        }
        className={cn(
          item.value != null && "[&>span:first-child]:pointer-events-none [&>span:first-child]:order-last",
          item.active && "bg-active",
        )}
      />
    </>
  );
}
