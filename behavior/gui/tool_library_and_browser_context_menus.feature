@gui @inspector
Feature: Tool Library Cutter Geometry Profiles, Material Presets, and Project Browser Context Menus
  As a CNC Machinist
  I want to browse and edit every cutter geometry profile and material cutting preset in the Tool Library dialog and invoke Project Browser right-click context menus across setups, operations, sketches, models, fixtures, keep-outs, and tools
  So that managing tooling and organizing CAM hierarchies in the desktop workspace is fast, safe, and reversible

  Scenario: Creating a custom cutter and cycling all 10 cutter profiles updates geometry controls and 2D schematics with stable layout
    Given an open desktop workspace
    When I create a custom cutter and cycle all 10 cutter profiles in the Tool Library dialog
    Then the Tool Library dialog stays within 1 px drift across 10 frames
    And the custom cutter switches to inch units, CCW spindle direction, and all 10 profiles

  Scenario: Creating all 3 undercut starter templates and expanding detail cards populates the Tool Library
    Given an open desktop workspace
    When I create all 3 undercut starter templates and expand detail sections in the Tool Library dialog
    Then the Tool Library dialog stays within 1 px drift across 10 frames
    And all 3 undercut starter templates are created in the Tool Library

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

  Scenario: Entering an unmatched Tool Library search query displays empty search results
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    When I perform Tool Library catalog action search-unmatched
    Then the Tool Library dialog stays within 1 px drift across 10 frames
    And the Tool Library confirms catalog action search-unmatched

  Scenario: Clearing an unmatched Tool Library search filter empties the search query
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    And an unmatched search query is active in the Tool Library dialog
    When I perform Tool Library catalog action clear-search-filter
    Then the Tool Library confirms catalog action clear-search-filter

  Scenario: Switching the active machine in the Tool Library dialog updates the machine scope
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    When I perform Tool Library catalog action switch-machine-scope
    Then the Tool Library confirms catalog action switch-machine-scope

  Scenario: Cloning a built-in cutter to My Tools increments global tool count
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    When I perform Tool Library catalog action clone-builtin
    Then the Tool Library dialog stays within 1 px drift across 10 frames
    And the Tool Library confirms catalog action clone-builtin

  Scenario: Duplicating a custom cutter in the Tool Library dialog appends a copy
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    And a built-in cutter has been cloned to My Tools in the Tool Library dialog
    When I perform Tool Library catalog action duplicate-selected
    Then the Tool Library confirms catalog action duplicate-selected

  Scenario: Adding, generating, and editing material presets updates the selected custom cutter
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    And a built-in cutter has been cloned to My Tools in the Tool Library dialog
    When I perform Tool Library preset or guard action edit-material-presets
    Then the Tool Library confirms preset or guard action edit-material-presets

  Scenario: Deleting a material preset from a custom cutter removes it
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    And a custom cutter with generated material presets is selected in the Tool Library dialog
    When I perform Tool Library preset or guard action delete-material-preset
    Then the Tool Library confirms preset or guard action delete-material-preset

  Scenario: Canceling deletion of an in-use custom cutter keeps it in the global Tool Library
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    And a cloned custom cutter is synced and referenced by the active operation
    When I perform Tool Library preset or guard action cancel-in-use-delete
    Then the Tool Library confirms preset or guard action cancel-in-use-delete

  Scenario: Confirming deletion of an in-use custom cutter removes it globally while keeping the project copy
    Given an open desktop workspace
    And the workspace contains an operation referencing a custom cutter in the tool library
    And a cloned custom cutter is synced and referenced by the active operation
    When I perform Tool Library preset or guard action confirm-in-use-delete
    Then the Tool Library confirms preset or guard action confirm-in-use-delete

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

  Scenario: Deleting a sketch entity via the Project Browser context menu removes it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    When I invoke Project Browser item action delete-sketch-entity
    Then Project Browser confirms item action delete-sketch-entity

  Scenario: Showing a hidden sketch via the Project Browser context menu makes it visible
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And LayoutSketchA is hidden via the Project Browser context menu
    When I invoke Project Browser item action show-sketch
    Then Project Browser confirms item action show-sketch

  Scenario: Deleting a duplicated sketch via the Project Browser context menu removes it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And LayoutSketchA has been duplicated via the Project Browser context menu
    When I invoke Project Browser item action delete-duplicated-sketch
    Then Project Browser confirms item action delete-duplicated-sketch

  Scenario: Unsuppressing a suppressed keep-out via the Project Browser context menu re-enables it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And ClampKeepOutA is suppressed via the Project Browser context menu
    When I invoke Project Browser item action unsuppress-keepout
    Then Project Browser confirms item action unsuppress-keepout

  Scenario: Deleting a duplicated keep-out via the Project Browser context menu removes it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And ClampKeepOutA has been duplicated via the Project Browser context menu
    When I invoke Project Browser item action delete-duplicated-keepout
    Then Project Browser confirms item action delete-duplicated-keepout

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

  Scenario: Deleting a duplicated setup via the Project Browser context menu removes it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And SetupAlpha has been duplicated via the Project Browser context menu
    When I invoke Project Browser setup action delete-duplicated-setup
    Then Project Browser confirms setup action delete-duplicated-setup

  Scenario: Showing and unsuppressing an operation via the Project Browser context menu re-enables it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And FaceOpAlpha is hidden and suppressed via the Project Browser context menu
    When I invoke Project Browser setup action show-unsuppress-operation
    Then Project Browser confirms setup action show-unsuppress-operation

  Scenario: Deleting a duplicated operation via the Project Browser context menu removes it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And FaceOpAlpha has been duplicated via the Project Browser context menu
    When I invoke Project Browser setup action delete-duplicated-operation
    Then Project Browser confirms setup action delete-duplicated-operation

  Scenario: Unsuppressing a fixture via the Project Browser context menu re-enables it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And ToeClampAlpha is suppressed via the Project Browser context menu
    When I invoke Project Browser setup action unsuppress-fixture
    Then Project Browser confirms setup action unsuppress-fixture

  Scenario: Deleting a duplicated fixture via the Project Browser context menu removes it
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And ToeClampAlpha has been duplicated via the Project Browser context menu
    When I invoke Project Browser setup action delete-duplicated-fixture
    Then Project Browser confirms setup action delete-duplicated-fixture

  Scenario: Undoing a Project Browser fixture deletion restores the deleted fixture
    Given an open desktop workspace
    And the workspace contains a full project hierarchy with models, sketches, keep-out regions, setups, fixtures, operations, and tools
    And a duplicated fixture has been deleted via the Project Browser context menu
    When I invoke undo
    Then the deleted fixture is restored in the active setup
