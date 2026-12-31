@gui @inspector
Feature: Friendly Operation Inspector Summary Strip, Procedural Diagrams, and Progressive Disclosure
  As a CNC Machinist
  I want the Operation Inspector to keep a compact summary and health strip pinned above every tab, show clear procedural diagrams for clearances, engagement, spindle load, and entry linking, place strategy-specific pass controls first, and keep unused advanced sections collapsed below the fold
  So that I can understand and adjust critical cutting parameters at a glance without hunting through long forms or losing sight of operation status

  @ignore
  Scenario Outline: Pinned Operation Summary and Health Strip remains visible across the <tab> operation inspector tab
    Given an open desktop workspace
    And the workspace contains a setup with a selected milling operation
    When I select the <tab> tab in the Operation Inspector
    Then the pinned Operation Summary and Health Strip is rendered above the tab bar
    And the summary strip displays the operation status badge
    And the summary strip displays the assigned tool chip and cut telemetry

    Examples:
      | tab      |
      | tool     |
      | geometry |
      | heights  |
      | passes   |
      | linking  |

  @ignore
  Scenario: Clicking the assigned tool chip in the Operation Summary Strip navigates to the Tool tab
    Given an open desktop workspace
    And the workspace contains a setup with a selected milling operation on the Passes tab
    When I click the assigned tool chip in the Operation Summary Strip
    Then the Operation Inspector active tab switches to the Tool tab

  @ignore
  Scenario Outline: Procedural <diagram_kind> diagram renders with fixed height within 1 px drift and zero exotic glyphs in <theme> theme
    Given an open desktop workspace
    And the workspace contains an operation configured for the <diagram_kind> diagram
    When I inspect the <diagram_kind> diagram in the Operation Inspector in <theme> theme
    Then the <diagram_kind> diagram renders with non-zero dimensions and height drift within 1 px across 10 frames
    And the <diagram_kind> diagram renders zero missing glyphs

    Examples:
      | diagram_kind                  | theme |
      | z-height-clearance-stack      | dark  |
      | z-height-clearance-stack      | light |
      | rotary-radial-clearance-stack | dark  |
      | cut-engagement-stepdown       | dark  |
      | cut-engagement-stepdown       | light |
      | spindle-load-deflection-bars  | dark  |
      | entry-lead-in-schematic       | dark  |
      | entry-lead-in-schematic       | light |

  @ignore
  Scenario: Passes tab places the strategy-specific primary card ahead of Depth Passes and Stock to Leave
    Given an open desktop workspace
    And the workspace contains a setup with a selected 2D Pocket operation
    When I inspect the vertical card order of the Passes tab in the Operation Inspector
    Then the strategy-specific primary card appears above Depth Passes and Stock to Leave

  @ignore
  Scenario Outline: Unconfigured secondary <section_kind> card starts collapsed by default in the Operation Inspector
    Given an open desktop workspace
    And the workspace contains a setup with a default milling operation
    When I open the tab containing the <section_kind> section in the Operation Inspector
    Then the <section_kind> disclosure card starts in the collapsed state

    Examples:
      | section_kind                 |
      | advanced-feeds               |
      | rest-machining               |
      | rotary-indexing              |
      | holding-tabs                 |
      | toolpath-clearance-inspector |

  @ignore
  Scenario Outline: Expanding a collapsed <section_kind> disclosure card reveals its controls without layout drift
    Given an open desktop workspace
    And the workspace contains a setup with a default milling operation
    When I expand the <section_kind> disclosure card in the Operation Inspector
    Then the <section_kind> disclosure card transitions to the expanded state with visible controls
    And the Operation Inspector stays within 1 px drift across 10 frames

    Examples:
      | section_kind                 |
      | advanced-feeds               |
      | rest-machining               |
      | rotary-indexing              |
      | holding-tabs                 |
      | toolpath-clearance-inspector |

  @ignore
  Scenario Outline: Configured active <section_kind> card auto-expands when opening the Operation Inspector
    Given an open desktop workspace
    And the workspace contains an operation with <section_kind> explicitly configured
    When I open the tab containing the <section_kind> section in the Operation Inspector
    Then the <section_kind> disclosure card starts in the expanded state

    Examples:
      | section_kind    |
      | rest-machining  |
      | holding-tabs    |
      | rotary-indexing |
