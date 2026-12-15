-- Prints the accessibility elements of an app window, one per line:
-- role|name|description|value|x,y|WxH
on run argv
  set targetPid to (item 1 of argv) as integer
  set needle to item 2 of argv
  set limitCount to 80
  if (count of argv) >= 3 then set limitCount to (item 3 of argv) as integer
  tell application "System Events"
    tell (first process whose unix id is targetPid)
      set elems to entire contents of window 1
      set hits to {}
      repeat with e in elems
        try
          set r to role of e
          set n to ""
          set d to ""
          set v to ""
          try
            if name of e is not missing value then set n to name of e as text
          end try
          try
            if description of e is not missing value then set d to description of e as text
          end try
          try
            if value of e is not missing value then set v to value of e as text
          end try
          set rowText to (r & "|" & n & "|" & d & "|" & v)
          if needle is "" or rowText contains needle then
            set p to position of e
            set sz to size of e
            set rowText to rowText & "|" & (item 1 of p) & "," & (item 2 of p) & "|" & (item 1 of sz) & "x" & (item 2 of sz)
            if (count of hits) < limitCount then set end of hits to rowText
          end if
        end try
      end repeat
      set AppleScript's text item delimiters to linefeed
      return hits as text
    end tell
  end tell
end run
