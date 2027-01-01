@workspace @tools
Feature: First-Class Tool Library Document Tabs and Portable Tool Libraries
  As a CNC Machinist
  I want to open project, global, built-in starter, and portable tool library files in first-class workspace document tabs with copy-on-write built-in auto-forking, first-time Save As with visible file paths, per-tab Undo, unified dirty close prompts, Fusion 360 import, and portable project tool file linking in chipz archives
  So that I can edit, organize, and share cutter libraries alongside my CAM projects without modal dialog lock-in or accidental changes to built-in starter tools

  @ignore @gui
  Scenario Outline: Opening <library_source> tool library opens a first-class Tool Library document tab
    Given an open desktop workspace
    And a saved portable tool library file exists on disk
    When I open the <library_source> tool library into a workspace document tab
    Then the active workspace tab has the tool-library document kind badge
    And the active tool library document tab displays the <library_source> library source
    And the active tool library document tab stays within 1 px drift across 10 frames

    Examples:
      | library_source      |
      | project-tools       |
      | global-user-tools   |
      | builtin-starter     |
      | portable-tools-file |

  @ignore @gui
  Scenario: First edit on a built-in starter tool library tab forks an unsaved custom copy without altering built-in tools
    Given an open desktop workspace
    And the built-in starter tool library is open in a workspace document tab
    When I edit a cutter parameter in the active tool library document tab
    Then the active tool library document tab forks into an unsaved custom library marked dirty
    And the active tool library tab header displays the Unsaved path indicator
    And the built-in starter tool library remains read-only and unmodified

  @ignore @gui
  Scenario: First-time Save on an unsaved tool library tab opens Save As and displays the saved file path
    Given an open desktop workspace
    And an unsaved forked tool library document tab is active
    When I invoke Save on the active unsaved tool library document tab and confirm the Save As file path
    Then the Save As dialog opens for a .tools.toml file defaulting to the active project directory
    And the saved tool library file exists on disk with the edited cutter
    And the active tool library tab header displays the saved file path
    And the active tool library document tab has no unsaved indicator

  @ignore @gui
  Scenario: Opening a saved portable tool library file loads it directly into a clean document tab
    Given an open desktop workspace
    And a saved portable tool library file exists on disk
    When I open the portable tool library file from the desktop workspace
    Then the active workspace tab displays the loaded portable tool library cutters
    And the active tool library tab header displays the loaded file path
    And the active tool library document tab has no unsaved indicator

  @ignore @gui
  Scenario: Undoing an edit inside a tool library document tab reverts the modified cutter parameter
    Given an open desktop workspace
    And a custom tool library document tab has an uncommitted cutter parameter edit
    When I invoke undo
    Then the active tool library document tab reverts the cutter parameter to its prior value

  @ignore @gui
  Scenario Outline: Closing an unsaved tool library document tab with <choice> action follows the unified dirty prompt
    Given an open desktop workspace
    And an unsaved forked tool library document tab is active
    When I request to close the active tool library document tab and choose <choice>
    Then the tool library document tab close prompt resolves according to <choice>

    Examples:
      | choice  |
      | cancel  |
      | discard |
      | save    |

  @ignore @gui
  Scenario: Importing a Fusion 360 tool library inside a Tool Library tab populates cutters and marks the tab dirty
    Given an open desktop workspace
    And a custom tool library document tab is active
    When I import a Fusion 360 tool library file inside the active tool library document tab
    Then the active tool library document tab lists the imported Fusion 360 cutters
    And the active tool library document tab is marked dirty

  @ignore @gui
  Scenario Outline: Tool Library document tab badge renders within 1 px drift and zero exotic glyphs in <theme> theme
    Given an open desktop workspace
    And an open tool library document tab beside a CAM project tab
    When I inspect the workspace tab bar with a tool library tab in <theme> theme
    Then the workspace tab bar displays the T document badge with height drift within 1 px
    And the workspace tab bar renders zero missing glyphs

    Examples:
      | theme |
      | light |
      | dark  |

  @ignore @project
  Scenario: Loading a portable project directory linked to an external tool library file resolves its cutters
    Given a portable project directory linking an external tool library file via tools_file
    When I load the portable project and inspect its resolved tool library
    Then the loaded project resolves the cutters from the linked external tool library file
    And the project embedded tool list remains intact for backward compatibility

  @ignore @project
  Scenario: Rejecting a project tools_file reference with parent directory traversal
    Given a project configuration specifying a parent-traversal path in tools_file
    When I validate the portable project tool library reference
    Then the project tool library reference is rejected with a parent-traversal-in-file-ref error

  @ignore @project
  Scenario: Packing a project with a linked external tool library embeds it under tools in a chipz archive
    Given a portable project directory linking an external tool library file via tools_file
    When I pack the portable project into a chipz archive
    Then the chipz archive contains the embedded tool library file under tools

  @ignore @project
  Scenario: Unpacking a chipz archive with an external tool library preserves linked cutters in an isolated directory
    Given a packed chipz archive containing an embedded external tool library file
    When I unpack the chipz archive in an isolated directory and inspect its tool library
    Then the unpacked project resolves the embedded tool library cutters from tools
