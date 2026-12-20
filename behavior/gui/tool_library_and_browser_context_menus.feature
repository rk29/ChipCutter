@gui @inspector
Feature: Tool Library Cutter Geometry Profiles, Material Presets, and Project Browser Context Menus
  As a CNC Machinist
  I want to browse and edit every cutter geometry profile and material cutting preset in the Tool Library dialog and invoke Project Browser right-click context menus across setups, operations, sketches, models, fixtures, keep-outs, and tools
  So that managing tooling and organizing CAM hierarchies in the desktop workspace is fast, safe, and reversible

  Scenario: Creating a custom cutter and cycling all 10 cutter profiles updates geometry controls and 2D schematics with stable layout
    Given an open desktop workspace
    When I create a custom cutter and cycle all 10 cutter profiles in the Tool Library dialog
    Then the Tool Library dialog stays within 1 px drift across 10 frames, toggles unit and spindle direction, and switches all 10 profiles

  Scenario: Creating all 3 undercut starter templates and expanding detail cards populates the Tool Library
    Given an open desktop workspace
    When I create all 3 undercut starter templates and expand detail sections in the Tool Library dialog
    Then the Tool Library dialog stays within 1 px drift across 10 frames and creates all 3 undercut starter templates

  Scenario Outline: Switching the Tool Library scope filter to <scope> activates the scope pill
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    When I switch the Tool Library scope filter to <scope>
    Then the Tool Library activates the <scope> scope filter pill

    Examples:
      | scope           |
      | preferred-tools |
      | custom-tools    |
      | all-tools       |

  Scenario: Searching tools, clearing the search filter, and switching active machine scope updates the Tool Library view
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    When I search for an unmatched tool, clear the filter, and switch the active machine in the Tool Library dialog
    Then the Tool Library dialog stays within 1 px drift across 10 frames, clears the search query, and switches the active machine

  Scenario: Cloning a built-in cutter, duplicating it, and managing material cutting presets updates the Tool Library
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    When I clone and duplicate a built-in cutter and generate, edit, and delete material presets in the Tool Library dialog
    Then cloning and duplicating increment global tool count and presets are added, generated, edited, and deleted

  Scenario: Deleting an in-use custom cutter prompts for confirmation, honors Cancel, and retains the project copy on Confirm
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    When I sync a cloned cutter into an active operation and test Cancel then Confirm deletion in the Tool Library dialog
    Then Cancel preserves the global cutter and Confirm removes it from global tools while keeping the embedded project copy

  Scenario Outline: Invoking Project Browser context menu actions on the <category> node updates project state
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    When I invoke Project Browser context menu actions on the <category> node
    Then the <category> Project Browser context menu updates project state with 0 exotic glyphs

    Examples:
      | category      |
      | project-root  |
      | model         |
      | sketch-entity |
      | sketch        |
      | keepout       |
      | tools         |

  Scenario Outline: Invoking Project Browser context menu actions on the <category> hierarchy updates setups, operations, and fixtures
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    When I invoke Project Browser context menu actions on the <category> hierarchy
    Then the <category> Project Browser context menu applies every action with 0 exotic glyphs

    Examples:
      | category       |
      | setups-and-add |
      | operation      |
      | fixture        |

  Scenario: Undoing a Project Browser fixture deletion restores the deleted fixture
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And a duplicated fixture has been deleted via the Project Browser context menu
    When I invoke undo
    Then the deleted fixture is restored in the active setup
