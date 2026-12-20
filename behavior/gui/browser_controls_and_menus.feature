@gui @browser
Feature: Project Browser Controls, Inline Renaming, and Context Menus
  As a CNC Machinist
  I want Project Browser row controls to stay stationary on hover with Delete safely isolated, inline renaming to commit or cancel cleanly, and context menu actions to support Undo
  So that I can manage operations, keep-out regions, setups, fixtures, and tools in the Project Browser safely and efficiently

  Scenario: Hovering over a hidden operation's visibility or suppression control keeps it stationary and prevents Delete from appearing under the cursor
    Given an open project with hidden-operation in the Project Browser
    When I hover over the hidden-operation-visibility-control in the Project Browser
    And I click the operation-visibility-control in the Project Browser
    Then the operation hover controls remain stationary with Delete positioned strictly to the left
    And clicking the operation-visibility-control toggles state without deleting the item

  Scenario: Hovering over a keep-out row in the Project Browser keeps suppression controls stationary and places Delete leftmost
    Given an open project with keep-out-region-and-setups in the Project Browser
    When I hover over the keep-out-region-suppression-control in the Project Browser
    And I click the keep-out-suppression-control in the Project Browser
    Then the keep-out-region hover controls remain stationary with Delete positioned strictly to the left
    And clicking the keep-out-suppression-control toggles state without deleting the item

  Scenario: Hovering over single and multi-setup rows in the Project Browser keeps status controls stationary and places Delete leftmost
    Given an open project with keep-out-region-and-setups in the Project Browser
    When I hover over the single-setup-row in the Project Browser
    And I hover over the first-setup-row-after-adding-second in the Project Browser
    Then the setup hover controls remain stationary with Delete positioned strictly to the left

  Scenario: Canceling inline rename on Escape in the Project Browser preserves the original operation name
    Given an open project with named-operation in the Project Browser
    When I start inline renaming on the operation in the Project Browser
    And I finish inline renaming on the operation by canceling-with-escape
    Then inline renaming cancels-and-preserves-original operation name

  Scenario: Committing inline rename on Enter in the Project Browser applies the new operation name
    Given an open project with named-operation in the Project Browser
    When I start inline renaming on the operation in the Project Browser
    And I finish inline renaming on the operation by committing-with-enter
    Then inline renaming commits-and-applies-new operation name

  Scenario: Undoing an inline operation rename in the Project Browser restores the original name
    Given an open project with named-operation in the Project Browser
    And the operation has been renamed inline in the Project Browser
    When I invoke undo
    Then undo restores the original operation name in the Project Browser

  Scenario: Project Browser context menu applies a keep-out region to active setup operations
    Given an open project with context-menu-items in the Project Browser
    When I apply the keep-out region to active setup operations from its Project Browser context menu
    Then the keep-out region is linked to active setup operations
    And active setup operations are marked out of date

  Scenario: Project Browser context menu suppresses a keep-out region on active setup operations
    Given an open project with context-menu-items in the Project Browser
    And the keep-out region has been applied to active setup operations in the Project Browser
    When I suppress the keep-out region from its Project Browser context menu
    Then the keep-out region is suppressed in the Project Browser
    And active setup operations are marked out of date

  Scenario Outline: Project Browser context menu duplicates a <target> and increments its count
    Given an open project with context-menu-items in the Project Browser
    When I duplicate the <target> from its Project Browser context menu
    Then duplicating the <target> increments its Project Browser count to 2

    Examples:
      | target  |
      | setup   |
      | fixture |

  Scenario: Project Browser context menu syncs an embedded tool from the machine library
    Given an open project with context-menu-items in the Project Browser
    When I sync the embedded tool from the machine library via the Project Browser context menu
    Then syncing the embedded tool marks affected operations as out of date

  Scenario: Project Browser context menu collapses all nested tree children
    Given an open project with context-menu-items in the Project Browser
    When I collapse all tree children from the project root context menu
    Then nested operation rows are hidden in the Project Browser

  Scenario: Project Browser context menu expands all nested tree children
    Given an open project with context-menu-items in the Project Browser
    And all nested tree children are collapsed in the Project Browser
    When I expand all tree children from the project root context menu
    Then nested sketch entity rows are visible in the Project Browser

  Scenario Outline: Undoing a Project Browser <action> context menu action restores the prior project state
    Given an open project with context-menu-items in the Project Browser
    And a Project Browser <action> context menu action has been applied
    When I invoke undo
    Then undo restores the prior state for the <action> context menu action

    Examples:
      | action            |
      | keepout-suppress  |
      | duplicate-setup   |
      | duplicate-fixture |
      | tool-sync         |
