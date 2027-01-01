@gui @workspace @inspector @machines @post
Feature: Cut Engagement Diagram Clarity, Single-Document Machine Tabs, and First-Time Save As
  As a CNC Machinist
  I want the Cut Engagement diagram to draw chamfer cutters flush with the bevel angle using plain-English Stepdown and Stepover labels and finish-pass bands, Machine and Post tabs to open directly from menus and Setup Inspector without a redundant sidebar, first-time Save to prompt Save As with a visible file path, and saving a forked built-in machine to ask whether to apply it to affected setups
  So that cutting parameters are readable at a glance and machine or post-processor files stay organized and unambiguous across projects

  @ignore
  Scenario: Cut engagement diagram aligns chamfer bevel and tapered cutter flank to the configured chamfer angle
    Given an open desktop workspace
    And a variable "chamfer_angle" with an arbitrary value between 30.0 and 60.0
    And the workspace contains a Chamfer operation configured with bevel angle $chamfer_angle degrees and a matching chamfer mill
    When I inspect the cut engagement diagram on the Passes tab
    Then the cut engagement diagram draws the chamfer bevel at $chamfer_angle degrees within 0.5 degrees
    And the tapered cutter flank sits flush along the chamfer bevel slope
    And the cut engagement diagram stays within 1 px drift across 10 frames

  @ignore
  Scenario Outline: Cut engagement diagram uses plain-English Stepdown and Stepover labels without shorthand in <theme> theme
    Given an open desktop workspace
    And the workspace contains a setup with a selected 2D Pocket operation
    When I inspect the cut engagement diagram on the Passes tab in <theme> theme
    Then the cut engagement diagram displays plain-English Stepdown and Stepover labels
    And the cut engagement diagram omits ap and ae shorthand text
    And the cut engagement diagram renders zero missing glyphs
    And the cut engagement diagram stays within 1 px drift across 10 frames

    Examples:
      | theme |
      | light |
      | dark  |

  @ignore
  Scenario: Cut engagement diagram renders a distinct finish-pass band when Facing finish stepdown is enabled
    Given an open desktop workspace
    And a variable "finish_step" with an arbitrary value between 0.15 and 0.40
    And the workspace contains a Facing operation with a finish stepdown of $finish_step mm
    When I inspect the cut engagement diagram on the Passes tab
    Then the cut engagement diagram renders a distinct finish-pass band at the bottom of the stepdown stack
    And the cut engagement diagram readout includes the $finish_step mm finish stepdown
    And the cut engagement diagram stays within 1 px drift across 10 frames

  @ignore
  Scenario Outline: Opening <menu_target> from the profile manager submenu focuses a single-document tab without a sidebar
    Given an open desktop workspace
    And saved custom machine and post-processor files exist on disk
    When I select <menu_target> from the profile manager submenu
    Then the active workspace tab displays the requested <menu_target> profile document
    And the active profile document tab omits the left preset library sidebar
    And the active profile document tab stays within 1 px drift across 10 frames

    Examples:
      | menu_target       |
      | current-machine   |
      | builtin-machine   |
      | load-machine-file |
      | current-post      |
      | builtin-post      |
      | load-post-file    |

  @ignore
  Scenario: Setup Inspector Target CNC Machine row exposes Edit and Link machine file controls
    Given an open desktop workspace
    And the Setup Inspector is displaying the active setup target machine
    When I inspect the Target CNC Machine section in the Setup Inspector
    Then the Setup Inspector Target CNC Machine row displays the Edit button
    And the Setup Inspector Target CNC Machine row displays the Link .machine.toml File button
    And the Setup Inspector omits the Manage Machines button

  @ignore
  Scenario: Clicking Edit on Target CNC Machine in the Setup Inspector opens the active machine definition tab
    Given an open desktop workspace
    And the Setup Inspector is displaying the active setup target machine
    When I click the Edit button on Target CNC Machine in the Setup Inspector
    Then the active workspace tab displays the selected setup machine definition
    And the active machine definition tab omits the left preset library sidebar

  @ignore
  Scenario Outline: Unsaved forked <profile_kind> document tab displays an Unsaved path indicator before saving
    Given an open desktop workspace
    And a built-in <profile_kind> preset is open in a workspace document tab
    When I edit a parameter in the active <profile_kind> document tab
    Then the active <profile_kind> tab header displays the Unsaved path indicator
    And the active <profile_kind> document tab is marked dirty

    Examples:
      | profile_kind       |
      | machine-definition |
      | post-processor     |

  @ignore
  Scenario Outline: First-time Save on an unsaved <profile_kind> tab opens Save As and displays the saved file path
    Given an open desktop workspace
    And an unsaved forked <profile_kind> document tab displaying the Unsaved path badge is active
    When I invoke Save on the active unsaved <profile_kind> document tab and confirm the Save As file path
    Then the Save As dialog opens defaulting to the active project directory
    And the saved <profile_kind> file exists on disk at the chosen path
    And the active <profile_kind> tab header displays the saved file path
    And the active <profile_kind> document tab has no unsaved indicator

    Examples:
      | profile_kind       |
      | machine-definition |
      | post-processor     |

  @ignore
  Scenario Outline: Saving a forked built-in machine prompts to update affected setups and resolves <apply_choice>
    Given an open desktop workspace with two setups assigned to the same built-in machine
    And an unsaved forked copy of that built-in machine is open in a machine definition tab
    When I save the forked machine tab to a custom file and choose <apply_choice> in the Apply-to-Setups dialog
    Then the Apply-to-Setups confirmation dialog lists every affected setup by name within 1 px drift
    And the affected setups machine assignment matches <apply_choice>

    Examples:
      | apply_choice           |
      | apply-to-listed-setups |
      | keep-current-machine   |
