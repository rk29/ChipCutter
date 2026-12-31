@gui @workspace @backplot
Feature: Dedicated External G-Code Backplot Workspace Tabs
  As a CNC Machinist
  I want external G-code files to open in dedicated standalone backplot tabs with simultaneous 3D viewport, searchable G-code listing, playback scrubber, diagnostics, and unit-aware verification controls free of unrelated CAM menus
  So that I can inspect, scrub, re-verify, and reload external NC programs alongside active CAM projects without clutter or accidental CAM state conflicts

  @ignore
  Scenario: Opening an external G-code file creates a dedicated backplot tab beside an open CAM project tab
    Given an open desktop workspace with an open CAM project tab
    When I open an external G-code file from the desktop workspace
    Then the desktop workspace has both the CAM project tab and a dedicated NC backplot tab open
    And the active workspace tab has the gcode-backplot document kind badge

  @ignore
  Scenario: Re-opening an already open external G-code file focuses its existing backplot tab without creating a duplicate
    Given an open desktop workspace with an open dedicated backplot tab for an external G-code file
    And an open CAM project tab is currently active
    When I open the same external G-code file again from the desktop workspace
    Then the desktop workspace focuses the existing dedicated backplot tab
    And the total count of dedicated backplot tabs remains 1

  @ignore
  Scenario: Active dedicated backplot tab hides CAM authoring menus, toolbars, and status chrome
    Given an open desktop workspace with an active dedicated backplot tab
    When I inspect the shell chrome of the active dedicated backplot tab
    Then the menu bar and top toolbar expose backplot controls without CAM authoring menus
    And the status bar displays backplot verification telemetry without CAM setup counts

  @ignore
  Scenario: Closing a dedicated backplot tab closes immediately without prompting to save a CAM project
    Given an open desktop workspace with an active dedicated backplot tab
    When I close the active dedicated backplot tab
    Then the dedicated backplot tab closes immediately with no unsaved-changes prompt

  @ignore
  Scenario: Dedicated backplot workspace displays the interactive G-code listing, playback scrubber, diagnostics, and inspector together
    Given an open desktop workspace with an active dedicated backplot tab containing verified toolpaths
    When I inspect the panes of the active dedicated backplot workspace
    Then the left pane renders the interactive G-code listing and docked playback scrubber bar
    And the bottom pane renders backplot verification diagnostics
    And the right pane renders the collapsible backplot configuration inspector

  @ignore
  Scenario: Searching G-code text and jumping to the next verification issue scrolls and highlights the matching G-code line
    Given an open desktop workspace with an active dedicated backplot tab containing verification diagnostics
    When I step to the next verification issue in the backplot G-code listing
    Then the backplot G-code listing highlights the diagnostic source line
    And the backplot 3D playback cursor advances to the corresponding toolpath move

  @ignore
  Scenario: Editing backplot stock or parser settings displays the stale configuration indicator until re-verified
    Given an open desktop workspace with an active dedicated backplot tab containing verified toolpaths
    When I modify a backplot stock dimension without auto-reverify enabled
    Then the backplot inspector sticky header displays the stale re-verify indicator

  @ignore
  Scenario: Enabling opt-in auto-reverify in the backplot inspector triggers re-verification after a configuration change
    Given an open desktop workspace with an active dedicated backplot tab with auto-reverify enabled
    When I modify a backplot stock dimension in the backplot inspector
    Then the backplot tab automatically re-verifies the G-code against the updated stock
    And the backplot inspector clears the stale re-verify indicator

  @ignore
  Scenario Outline: Configuring backplot stock mode <stock_mode> and compute backend <backend_mode> updates verification execution
    Given an open desktop workspace with an active dedicated backplot tab
    When I configure backplot stock mode <stock_mode> and compute backend <backend_mode>
    And I re-verify the active dedicated backplot tab
    Then the backplot verification report records the <stock_mode> stock geometry
    And the backplot inspector reflects the <backend_mode> backend selection

    Examples:
      | stock_mode  | backend_mode |
      | box-min-max | auto         |
      | centered    | cpu          |
      | box-min-max | gpu          |

  @ignore
  Scenario Outline: Configuring backplot parser option <parser_option> updates external G-code parsing
    Given an open desktop workspace with an active dedicated backplot tab
    When I configure backplot parser option <parser_option>
    And I re-verify the active dedicated backplot tab
    Then the backplot verification report reflects the <parser_option> parser setting

    Examples:
      | parser_option        |
      | units-fallback-inch  |
      | arc-ijk-absolute     |
      | block-delete-enabled |

  @ignore
  Scenario Outline: Backplot inspector numeric controls format dimensions in <unit> display units
    Given an open desktop workspace configured for <unit> display units
    And an active dedicated backplot tab is open
    When I inspect the backplot configuration inspector
    Then the backplot inspector stock and tool numeric inputs display <unit> unit suffixes

    Examples:
      | unit       |
      | millimeter |
      | inch       |

  @ignore
  Scenario: Reloading a modified external G-code file from disk refreshes the backplot listing and diagnostics
    Given an open desktop workspace with an active dedicated backplot tab
    And the external G-code file has been modified on disk
    When I invoke Reload from Disk in the dedicated backplot tab
    Then the backplot G-code listing displays the updated file lines from disk
    And the backplot tab re-verifies the reloaded G-code program

  @ignore
  Scenario Outline: Pressing <shortcut_action> inside an active dedicated backplot tab executes its backplot shortcut
    Given an open desktop workspace with an active dedicated backplot tab prepared for <shortcut_action>
    When I press the keyboard shortcut for <shortcut_action> in the dedicated backplot tab
    Then the dedicated backplot tab reflects the <shortcut_action> state

    Examples:
      | shortcut_action       |
      | space-toggle-playback |
      | escape-clear-search   |

  @ignore
  Scenario: Exporting a backplot verification report writes a structured JSON file matching active diagnostics
    Given an open desktop workspace with an active dedicated backplot tab containing verified toolpaths
    When I export the backplot verification JSON report
    Then the exported JSON report file exists on disk
    And the exported JSON report diagnostic count matches the active backplot diagnostics

  @ignore
  Scenario: Opening an external G-code file adds it to Open Recent for direct reopening
    Given an open desktop workspace
    When I open an external G-code file from the desktop workspace
    Then the Open Recent menu list includes the opened external G-code file entry

  @ignore
  Scenario Outline: Dedicated backplot tab bar and workspace panels maintain within 1 px drift and zero exotic glyphs in <theme> theme
    Given an open desktop workspace with an active dedicated backplot tab beside a CAM project tab
    When I inspect the dedicated backplot workspace in <theme> theme
    Then the dedicated backplot tab bar and inspector stay within 1 px drift across 10 frames
    And the dedicated backplot workspace renders zero missing glyphs

    Examples:
      | theme |
      | light |
      | dark  |
