-- Finds the first button/static text/link whose name or description equals argv 2,
-- tries AXPress and returns: status|role|name|description|x,y|WxH
-- status is "pressed", "found" (AXPress refused; click x,y instead) or "NOTFOUND".
on run argv
  set targetPid to (item 1 of argv) as integer
  set needle to item 2 of argv
  tell application "System Events"
    tell (first process whose unix id is targetPid)
      set elems to entire contents of window 1
      repeat with e in elems
        try
          set r to role of e
          set n to ""
          set d to ""
          try
            if name of e is not missing value then set n to name of e as text
          end try
          try
            if description of e is not missing value then set d to description of e as text
          end try
          if (r is "AXButton" or r is "AXStaticText" or r is "AXLink" or r is "AXMenuItem") and (n is needle or d is needle) then
            set p to position of e
            set sz to size of e
            set rowText to (r & "|" & n & "|" & d & "|" & (item 1 of p) & "," & (item 2 of p) & "|" & (item 1 of sz) & "x" & (item 2 of sz))
            try
              perform action "AXPress" of e
              return "pressed|" & rowText
            on error
              return "found|" & rowText
            end try
          end if
        end try
      end repeat
      return "NOTFOUND"
    end tell
  end tell
end run
