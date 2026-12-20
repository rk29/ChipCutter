@automation
Feature: Command-Line Setup Stock, Work Coordinate Systems, Model Poses, Operations, and Workholding
  As a CNC Machinist
  I want to configure setup stock shapes, work coordinate origins and alignments, rotary kinematics, model poses, operations, and workholding fixtures or wizards from the command-line
  So that multi-setup 3-axis and 4-axis jobs can be scripted end-to-end with explicit persistence checks

  Scenario Outline: Command-line setup stock mode <mode> persists its configured geometry
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I configure <mode> stock on the setup via the command-line
    Then the reloaded project persists <mode> stock and the command-line JSON echoes the setup ID

    Examples:
      | mode              |
      | relative-box      |
      | fixed-box         |
      | relative-cylinder |
      | fixed-cylinder    |

  Scenario: Command-line setup work coordinate system configures slot, datum pin, and alignment
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I configure setup work coordinate slot, fixture datum pin, and face alignment via the command-line
    Then the command-line setup WCS JSON reports a probed datum pin and persists the setup alignment

  Scenario: Command-line setup stock carryover links and clears a downstream setup
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I add a second setup and link then clear stock carryover via the command-line
    Then both command-line carryover updates exit zero and the reloaded project persists the unlinked downstream setup

  Scenario: Command-line setup configuration rejects invalid stock modes and work coordinate options
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I submit invalid setup stock and work coordinate flags via the command-line
    Then every invalid command-line setup request exits non-zero with a non-empty diagnostic message

  Scenario: Command-line setup rotary kinematics and target bodies persist across reload
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I configure 4th-axis rotary kinematics, post profile, and target bodies via the command-line
    Then the command-line setup JSON confirms post profile grbl and cleared target bodies

  Scenario Outline: Command-line model transforms persist at <scope> scope
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I apply command-line model transforms at <scope> scope
    Then the reloaded project persists the <scope> transform with non-empty command-line output

    Examples:
      | scope          |
      | project-model  |
      | setup-pose     |
      | part-placement |

  Scenario: Command-line setup-pose transform rejects non-rigid scaling and mirroring
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit non-rigid scaling and mirroring on a setup-pose transform via the command-line
    Then both non-rigid command-line setup transform requests exit non-zero with non-empty error messages

  Scenario Outline: Command-line operation authoring configures <family> strategies and parameters
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I add and edit a <family> operation via the command-line
    Then the command-line operation JSON confirms the persisted <family> operation ID and overrides

    Examples:
      | family            |
      | 2d-milling        |
      | 3d-surfacing      |
      | specialty-cutting |
      | rotary-indexing   |

  Scenario: Command-line operation geometry selection binds CAD faces, edges, holes, and sketches
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I bind CAD geometry and a 2D sketch region to command-line operations
    Then the command-line operation selection outputs exit zero and persist the bound geometry

  Scenario: Command-line operation lifecycle suppresses, duplicates, reorders, and removes operations
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I suppress, duplicate, and remove a command-line operation after reordering it
    Then the command-line operation lifecycle commands exit zero and leave the duplicate removed

  Scenario: Command-line operation commands reject unknown strategies and invalid parameters
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    When I submit an unknown operation strategy and invalid cutting overrides via the command-line
    Then every invalid command-line operation request exits non-zero with a non-empty diagnostic message

  Scenario Outline: Command-line parametric workholding adds and removes a <fixture> fixture
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I add, list, and remove a parametric <fixture> fixture via the command-line
    Then the command-line workholding JSON confirms the <fixture> fixture ID in the setup list and removal response

    Examples:
      | fixture    |
      | vise       |
      | clamp      |
      | spoilboard |
      | vblock     |
      | parallels  |
      | block-123  |
      | rotary     |

  Scenario: Command-line modular fixture plate snaps dowel pins and bolt-down clamps
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I add a modular fixture plate with snapped dowel pin and clamp via the command-line
    Then the command-line workholding JSON reports a fixture ID, pin ID, and clamp ID

  Scenario Outline: Command-line workholding <wizard> wizard generates multi-setup tooling
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run the command-line <wizard> workholding wizard
    Then the command-line <wizard> wizard JSON confirms generated multi-setup outputs

    Examples:
      | wizard     |
      | flip-jig   |
      | plate-flip |
      | soft-jaws  |

  Scenario: Command-line workholding rejects invalid fixture presets and parameters
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I submit invalid workholding fixture presets and parameters via the command-line
    Then every invalid command-line workholding request exits non-zero with a non-empty diagnostic message
